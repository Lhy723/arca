//! Simple shell: sidebar navigation, search input, virtualized results, theme
//! switching and window material selection.
//!
//! Search runs the read-only WinGet adapter off the UI thread. Rows are real
//! community-source results; this shell never installs, updates or removes
//! anything.

use std::ops::Range;
use std::rc::Rc;

use crate::i18n;
use arca_core::{
    Appearance, AvailableUpdate, CandidateOutcome, CatalogApp, CatalogDetails, ChoiceReason,
    ClosedWindowMode, Consent, Decision, DiagnosticsReport, IdentityRegistry, InstallScope,
    InstalledInstance, JobReport, Language, MaintenanceWindow, MappingGroup, OperationKind,
    OperationRequest, Ownership, PackageRef, ProviderCapabilities, ProviderHealth, ProviderKind,
    Selection, SkipReason, SourceKey, SourceReport, UpdateInteractions, UpdatePlan, UpdatePolicy,
    UpdateTarget, select, update_plan,
};

use arca_runtime::{AuditRecord, PassPaths};
use arca_service::{JobOutcome, OperationService};

use crate::clock;
use arca_storage::{
    CatalogCache, CatalogStore, Collection, MappingStore, PreferenceStore, Preferences,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::sidebar::{
    Sidebar, SidebarGroup, SidebarMenu, SidebarMenuItem, SidebarToggleButton,
};
use gpui_kit::component::{
    ActiveTheme as _, Icon, Sizable as _, Theme, ThemeMode, VirtualListScrollHandle, h_flex,
    v_flex, v_virtual_list,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::catalog;
use crate::material::Material;
use crate::sources::Source;
use crate::tray::{self, Tray, TrayCommand};

actions!(arca_shell, [OpenSettings, FocusSearch]);

/// Top-level navigation destinations of the shell.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Discover,
    Library,
    Updates,
    Tasks,
    Settings,
}

/// Which lists an operation's completion must reload. The library always is,
/// because ownership decides what a row may offer; the update list only when
/// it is the section on screen, because a hidden list reloads when it is next
/// opened and re-checking every manager costs seconds.
fn lists_to_reload(section: Section) -> (bool, bool) {
    match section {
        Section::Updates => (true, true),
        Section::Discover | Section::Library | Section::Tasks | Section::Settings => (true, false),
    }
}

impl Section {
    fn label(self) -> &'static str {
        match self {
            Section::Discover => "Discover",
            Section::Library => "Library",
            Section::Updates => "Updates",
            Section::Tasks => "Tasks",
            Section::Settings => "Settings",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Section::Discover => IconName::Compass,
            Section::Library => IconName::Library,
            Section::Updates => IconName::CircleArrowUp,
            Section::Tasks => IconName::ListTodo,
            Section::Settings => IconName::Settings,
        }
    }
}

fn nav_item(
    section: Section,
    active: bool,
    language: Language,
    cx: &mut Context<Shell>,
) -> SidebarMenuItem {
    SidebarMenuItem::new(i18n::tr(language, section.label()))
        .icon(section.icon())
        .active(active)
        .on_click(cx.listener(
            move |this: &mut Shell, _: &ClickEvent, _: &mut Window, cx: &mut Context<Shell>| {
                this.open_section(section, cx);
            },
        ))
}

/// What the catalog pane currently shows.
enum Catalog {
    Idle,
    Loading {
        query: String,
    },
    Ready {
        query: String,
        apps: Vec<CatalogApp>,
        failures: Vec<catalog::SourceFailure>,
        /// When these results came from the offline cache instead of live sources.
        cached_at: Option<u64>,
    },
    Failed {
        query: String,
        message: String,
    },
}

/// Source health, as last observed off the UI thread.
enum Health {
    Probing,
    Known(Vec<catalog::SourceStatus>),
}

/// Arca's own Task Scheduler task, as last read from this Windows account.
enum SchedulerState {
    /// Not read yet.
    Idle,
    /// A request is in flight.
    Reading,
    /// No task with Arca's name exists.
    Missing,
    /// The task exists.
    Registered(arca_runtime::RegisteredTask),
    /// The task could not be read or written; the text is Task Scheduler's own.
    Failed(String),
}

/// A Task Scheduler change the user has confirmed but which has not run yet.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SchedulerIntent {
    Register,
    Remove,
}

/// The selected offering's detail pane.
enum Detail {
    Closed,
    Loading {
        package: PackageRef,
    },
    Ready {
        details: Box<CatalogDetails>,
        capabilities: ProviderCapabilities,
    },
    /// Several offerings exist but policy cannot pick one without a decision.
    ChoiceNeeded {
        app: CatalogApp,
        reason: ChoiceReason,
    },
    Failed {
        message: String,
    },
}

/// A consequential action waiting for, running, or settling.
/// A token per loader, so a completion that arrives after a newer load began
/// cannot overwrite the newer state with what it read earlier.
#[derive(Default)]
struct LoadGeneration(u64);

impl LoadGeneration {
    /// Starts a load and returns the token its completion must present.
    fn begin(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(1);
        self.0
    }

    fn is_current(&self, token: u64) -> bool {
        self.0 == token
    }
}

enum Action {
    None,
    Confirming {
        request: OperationRequest,
        offered_version: Option<String>,
    },
    Running {
        request: OperationRequest,
        /// The attempt this callback belongs to; a completion for any other
        /// attempt is ignored instead of replacing newer state.
        generation: u64,
    },
    Finished {
        outcome: Result<JobOutcome, String>,
    },
}

/// One provider-reported update plus the policy decision for it.
struct UpdateRow {
    update: AvailableUpdate,
    decision: Decision,
}

/// Update checking for the updates section.
enum Updates {
    Idle,
    Loading,
    Ready(Vec<UpdateRow>),
    Failed(String),
}

/// The observation naming exactly this package, if one exists.
///
/// Matching uses the source-qualified target: the same native id from another
/// provider or another bucket is a different package.
/// Whether an installed row matches the search text.
///
/// Both the source-qualified package id and the name the manager reported are searched, because
/// either one is what the row can show: typing "7-Zip" must find `7zip.7zip`.
fn instance_matches_query(instance: &InstalledInstance, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || instance.package.id.as_str().to_lowercase().contains(&query)
        || instance.label().to_lowercase().contains(&query)
}

fn installed_in<'a>(
    instances: &'a [InstalledInstance],
    package: &PackageRef,
) -> Option<&'a InstalledInstance> {
    let target = UpdateTarget::of_ref(package);
    instances
        .iter()
        .find(|instance| UpdateTarget::of(instance) == target)
}

/// What the detail pane offers for the selected offering.
///
/// An observed installation is never offered as a fresh install: the pane
/// either updates it or states that the source cannot update it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DetailOffer {
    Install,
    Update,
    UpToDate,
    ReadOnlyInstalled,
    ReadOnly,
}

/// Decides what the pane offers for one offering.
///
/// An installed package is never offered as a fresh install. It is offered as
/// an update only when the source can update it and the installed version is
/// not already the one the source lists; equal versions mean there is nothing
/// to do, not "update from 1.2.1 to 1.2.1".
fn detail_offer(
    installed: Option<&str>,
    offered: Option<&str>,
    capabilities: &ProviderCapabilities,
) -> DetailOffer {
    let Some(installed) = installed else {
        return if capabilities.install {
            DetailOffer::Install
        } else {
            DetailOffer::ReadOnly
        };
    };
    if !capabilities.update {
        DetailOffer::ReadOnlyInstalled
    } else if offered == Some(installed) {
        DetailOffer::UpToDate
    } else {
        DetailOffer::Update
    }
}

/// Durable maintenance records for the tasks section.
enum Tasks {
    Idle,
    Loading,
    Ready(Vec<AuditRecord>),
    Failed(String),
}

/// Read-only installed inventory for the library section.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum LibraryFilter {
    #[default]
    All,
    Updates,
    Excluded,
}

enum Library {
    Idle,
    Loading,
    Ready {
        instances: Vec<InstalledInstance>,
        /// When this inventory came from the offline cache.
        cached_at: Option<u64>,
        /// Sources that could not report their inventory this time.
        failures: Vec<catalog::SourceFailure>,
    },
}

/// Coalesces cache saves so the newest snapshot is the one that lands.
///
/// A save is asynchronous while the snapshot it carries is not: without this,
/// two overlapping saves can rename in the order they started and leave an older
/// catalog on disk. The spool keeps exactly one writer running and always hands
/// it the most recent snapshot.
#[derive(Debug, Default)]
pub(crate) struct CacheSpool {
    pending: std::sync::Mutex<Option<CatalogCache>>,
    writing: std::sync::atomic::AtomicBool,
}

impl CacheSpool {
    /// Stores `cache` and reports whether the caller must start a writer.
    pub(crate) fn queue(&self, cache: CatalogCache) -> bool {
        *self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(cache);
        !self.writing.swap(true, std::sync::atomic::Ordering::SeqCst)
    }

    /// Takes the newest snapshot, if there is one to write.
    pub(crate) fn take(&self) -> Option<CatalogCache> {
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
    }

    /// Ends a writer and reports whether a snapshot arrived while it ran.
    pub(crate) fn finish(&self) -> bool {
        self.writing
            .store(false, std::sync::atomic::Ordering::SeqCst);
        let pending = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .is_some();
        pending && !self.writing.swap(true, std::sync::atomic::Ordering::SeqCst)
    }
}

/// What a finished search should show.
#[derive(Debug, PartialEq)]
pub(crate) enum SearchDisplay {
    /// Something to list, with the sources that could not be asked.
    Results {
        apps: Vec<CatalogApp>,
        failures: Vec<crate::catalog::SourceFailure>,
        cached_at: Option<u64>,
    },
    /// Nothing to list, and why.
    Failed(String),
}

/// Decides what a finished search shows, including the offline fallback.
///
/// A failed search with nothing new to show falls back to the cached snapshot for
/// the same query, and says how old it is; with no cache it reports the failure
/// instead of an empty list that would look like "no such package".
pub(crate) fn search_display(
    outcome: crate::catalog::SearchOutcome,
    cached: Option<arca_storage::CachedSearch>,
) -> SearchDisplay {
    if outcome.apps.is_empty() && !outcome.failures.is_empty() {
        return match cached {
            Some(cached) => SearchDisplay::Results {
                apps: cached.apps,
                failures: outcome.failures,
                cached_at: Some(cached.observed_at_unix),
            },
            None => SearchDisplay::Failed(
                outcome
                    .failures
                    .iter()
                    .map(|failure| format!("{}: {}", failure.label, failure.message))
                    .collect::<Vec<_>>()
                    .join(" · "),
            ),
        };
    }
    SearchDisplay::Results {
        apps: outcome.apps,
        failures: outcome.failures,
        cached_at: None,
    }
}

/// What the previewed plan was computed from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PlanKey {
    instances: usize,
    updates: usize,
    minute: u16,
    policy: UpdatePolicy,
}

pub(crate) struct Shell {
    section: Section,
    collapsed: bool,
    dark: bool,
    material: Material,
    search: Entity<InputState>,
    /// Current search text, mirrored from the input so the library can filter
    /// without borrowing the input entity during render.
    search_text: String,
    _search_subscription: Subscription,
    catalog: Catalog,
    /// Provider filter for the Discover list; `None` shows every source.
    source_filter: Option<ProviderKind>,
    /// Indices into the ready catalog that pass the provider filter.
    ///
    /// Shared so the virtual list can read the same snapshot each frame instead
    /// of rebuilding it.
    visible: Rc<Vec<usize>>,
    /// Keyboard cursor inside `visible`, when the result list has focus.
    selected: Option<usize>,
    list_focus: FocusHandle,
    health: Health,
    detail: Detail,
    action: Action,
    library: Library,
    library_generation: LoadGeneration,
    updates: Updates,
    updates_generation: LoadGeneration,
    library_filter: LibraryFilter,
    /// Rows of the installed list that pass the filter and the query, shared with
    /// the virtual list so it is not rebuilt per frame.
    library_rows: Rc<Vec<usize>>,
    library_row_sizes: Rc<Vec<Size<Pixels>>>,
    library_scroll: VirtualListScrollHandle,
    tasks: Tasks,
    tasks_generation: LoadGeneration,
    /// Incremented per submitted search; completions for older queries are dropped.
    generation: u64,
    /// Incremented per opened detail; stale details never replace a newer one.
    detail_generation: u64,
    /// Incremented per confirmed operation; stale completions never land.
    action_generation: u64,
    item_sizes: Rc<Vec<Size<Pixels>>>,
    list_scroll: VirtualListScrollHandle,
    /// Identity mappings used to group offerings from different sources.
    registry: IdentityRegistry,
    /// Where user-defined identity mappings live, when a profile directory exists.
    mapping_store: Option<MappingStore>,
    /// Bundled mapping groups, shown in Settings for provenance.
    bundled_mappings: Vec<MappingGroup>,
    /// User groups loaded from the local mapping file.
    local_mappings: Vec<MappingGroup>,
    /// Why identity mappings could not be fully loaded, if they could not.
    mapping_warning: Option<String>,
    /// Source ranking and per-app overrides, loaded from user preferences.
    preferences: Preferences,
    /// Why persisted preferences could not be loaded, if they could not.
    preference_warning: Option<String>,
    /// Last observed searches and inventory, usable while sources are offline.
    cache: CatalogCache,
    /// Application icons for installed software, extracted off the UI thread.
    icons: crate::icon_cache::IconCache,
    /// Where the cache is written; `None` when no local app data directory exists.
    cache_store: Option<CatalogStore>,
    /// Keeps cache writes in order and drops superseded snapshots.
    cache_spool: std::sync::Arc<CacheSpool>,
    /// The previewed update plan, rebuilt only when one of its inputs changes:
    /// a frame must not walk and clone every update row again.
    plan_cache: std::cell::RefCell<Option<(PlanKey, UpdatePlan)>>,
    preference_store: Option<PreferenceStore>,
    /// Why the cache could not be loaded or cannot be persisted.
    cache_warning: Option<String>,
    /// Sources that could not be asked for updates, kept apart from the offline
    /// cache warning so one failure never masquerades as the other.
    updates_warning: Option<String>,
    /// Bundled editorial collections shown on the empty Discover pane.
    collections: Vec<Collection>,
    /// Title of the collection currently shown, if any.
    curated: Option<String>,
    /// Entries the shown collection had to hide because their source is
    /// unavailable here, so the count never claims more than can be offered.
    curated_skipped: Option<String>,
    /// The WinGet tag the current results came from, when they came from one.
    tag: Option<String>,
    /// Outcome of the last dry maintenance pass started from this window.
    pass_note: Option<String>,
    /// Confirmation shown in Settings after a local maintenance action.
    settings_note: Option<String>,
    /// Preferred interface language, loaded from preferences.
    language: Language,
    /// How light or dark colors are chosen.
    appearance: Appearance,
    /// Keeps the Windows app-theme observer alive while the shell exists.
    _appearance_observer: Option<Subscription>,
    /// What happens after the last window closes.
    closed_window: ClosedWindowMode,
    /// Set when a query was submitted and the results list should take the
    /// keys as soon as it exists; the list only appears after the search lands.
    focus_results: bool,
    /// Set when a focused element is going away and the search box should take
    /// the keys back on the next frame.
    restore_focus: bool,
    /// Guards the source probe so a slow, older answer cannot replace a newer one.
    probe_generation: LoadGeneration,
    /// Notification-area icon, present only while tray mode is selected.
    tray: Option<Tray>,
    /// Arca's own Task Scheduler task, as last read from this account.
    scheduler: SchedulerState,
    scheduler_generation: LoadGeneration,
    /// A confirmed Task Scheduler change that has not run yet.
    scheduler_intent: Option<SchedulerIntent>,
    /// The last Task Scheduler outcome, shown beside the mode controls.
    scheduler_note: Option<String>,
}

/// The tags Discover offers. Each is a classification WinGet publishes in the
/// manifest of the packages it carries, so a result is the source's own answer
/// rather than this app's guess.
const CATEGORY_TAGS: [&str; 6] = [
    "compression",
    "development",
    "terminal",
    "browser",
    "media",
    "security",
];

impl Shell {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.bind_keys([
            KeyBinding::new("ctrl-shift-f", OpenSettings, None),
            KeyBinding::new("ctrl-f", FocusSearch, None),
        ]);
        let identity = catalog::identity_setup();
        let (registry, mapping_store, mapping_warning) =
            (identity.registry, identity.store, identity.warning);
        let (bundled_mappings, local_mappings) = (identity.bundled, identity.local);
        let (preferences, preference_store, preference_warning) =
            match PreferenceStore::default_location() {
                Some(store) => match store.load() {
                    Ok(preferences) => (preferences, Some(store), None),
                    Err(error) => (Preferences::default(), Some(store), Some(error.to_string())),
                },
                None => {
                    let preferences = Preferences::default();
                    let warning = i18n::tr(
                        preferences.language(),
                        "No user profile directory was found; preferences will not persist.",
                    )
                    .to_owned();
                    (preferences, None, Some(warning))
                }
            };
        let language = preferences.language();
        let cache_store = CatalogStore::default_location();
        let (cache, cache_warning) = match &cache_store {
            Some(store) => match store.load() {
                Ok(cache) => (cache, None),
                Err(error) => (CatalogCache::default(), Some(error.to_string())),
            },
            None => (
                CatalogCache::default(),
                Some(
                    i18n::tr(
                        language,
                        "No local app data directory was found; offline results are disabled.",
                    )
                    .to_owned(),
                ),
            ),
        };

        let (collections, collections_warning) = match arca_storage::bundled_collections() {
            Ok(collections) => (collections, None),
            Err(error) => (
                Vec::new(),
                Some(i18n::fill(
                    i18n::tr(language, "Curated collections could not be loaded: {error}"),
                    &[("error", &error.to_string())],
                )),
            ),
        };
        let appearance = preferences.appearance();
        let dark = match appearance {
            Appearance::Dark => true,
            Appearance::Light => false,
            Appearance::System => matches!(
                window.appearance(),
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        };
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(i18n::tr(language, "WinGet · Store · Scoop"))
        });
        let subscription = cx.subscribe(
            &search,
            |this: &mut Shell,
             input: Entity<InputState>,
             event: &InputEvent,
             cx: &mut Context<Shell>| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    // The results header tells the reader that arrows select
                    // and Enter opens; that only holds once the list has the
                    // keys, and the list appears only when the search lands.
                    this.focus_results = true;
                    this.search_now(cx);
                    return;
                }
                // The library filters as the user types: an installed list of a
                // hundred rows is otherwise unfindable without scrolling.
                let text = input.read(cx).value().to_string();
                if text != this.search_text {
                    this.search_text = text;
                    this.refresh_library_rows();
                    cx.notify();
                }
            },
        );

        let closed_window = preferences.closed_window();
        let mut shell = Self {
            section: Section::Discover,
            collapsed: false,
            dark,
            material: Material::Solid,
            search,
            search_text: String::new(),
            _search_subscription: subscription,
            catalog: Catalog::Idle,
            source_filter: None,
            visible: Rc::new(Vec::new()),
            selected: None,
            focus_results: false,
            restore_focus: false,
            probe_generation: LoadGeneration::default(),
            list_focus: cx.focus_handle(),
            health: Health::Probing,
            detail: Detail::Closed,
            action: Action::None,
            library: Library::Idle,
            library_generation: LoadGeneration::default(),
            updates: Updates::Idle,
            updates_generation: LoadGeneration::default(),
            library_filter: LibraryFilter::All,
            library_rows: Rc::new(Vec::new()),
            library_row_sizes: catalog::item_sizes(0),
            library_scroll: VirtualListScrollHandle::new(),
            tasks: Tasks::Idle,
            tasks_generation: LoadGeneration::default(),
            generation: 0,
            detail_generation: 0,
            action_generation: 0,
            item_sizes: catalog::item_sizes(0),
            list_scroll: VirtualListScrollHandle::new(),
            registry,
            mapping_store,
            bundled_mappings,
            local_mappings,
            mapping_warning,
            preferences,
            preference_warning,
            cache,
            icons: crate::icon_cache::IconCache::default(),
            cache_store,
            cache_spool: std::sync::Arc::new(CacheSpool::default()),
            plan_cache: std::cell::RefCell::new(None),
            preference_store,
            cache_warning,
            updates_warning: None,
            collections,
            curated: None,
            curated_skipped: None,
            tag: None,
            pass_note: None,
            settings_note: None,
            language,
            appearance,
            _appearance_observer: None,
            closed_window,
            tray: None,
            scheduler: SchedulerState::Idle,
            scheduler_generation: LoadGeneration::default(),
            scheduler_intent: None,
            scheduler_note: None,
        };
        Theme::change(
            if dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            },
            None,
            cx,
        );
        let weak = cx.entity().downgrade();
        shell._appearance_observer = Some(window.observe_window_appearance(move |window, cx| {
            let _ = weak.update(cx, |this: &mut Shell, cx| {
                if this.appearance == Appearance::System {
                    this.apply_appearance(window, cx);
                }
            });
        }));
        if shell.closed_window == ClosedWindowMode::Tray {
            shell.apply_closed_window(ClosedWindowMode::Tray, cx);
        }
        if shell.closed_window == ClosedWindowMode::Scheduler {
            shell.refresh_scheduler(cx);
        }
        window.on_window_should_close(cx, |window, _cx| {
            if tray::active() {
                if !tray::hide_main_window() {
                    window.minimize_window();
                }
                false
            } else {
                true
            }
        });
        shell.search.update(cx, |state, cx| state.focus(window, cx));
        if let Some(warning) = collections_warning {
            shell.cache_warning = Some(match shell.cache_warning.take() {
                Some(existing) => format!("{existing} {warning}"),
                None => warning,
            });
        }
        shell.probe_source(cx);
        shell
    }

    /// Probes the source CLI once, off the UI thread.
    fn probe_source(&mut self, cx: &mut Context<Self>) {
        let generation = self.probe_generation.begin();
        let task = cx.background_executor().spawn(async { catalog::probe() });
        cx.spawn(async move |this, cx| {
            let health = task.await;
            let _ = this.update(cx, |shell: &mut Shell, cx| {
                if !shell.probe_generation.is_current(generation) {
                    return;
                }
                shell.health = Health::Known(health);
                cx.notify();
            });
        })
        .detach();
    }

    /// Turns one of the source's own tags into a results list.
    ///
    /// Only WinGet publishes tags, so this is a single-source query; the header
    /// says where the classification came from instead of implying all three.
    fn open_tag(&mut self, tag: &'static str, cx: &mut Context<Self>) {
        self.curated = None;
        self.curated_skipped = None;
        self.tag = Some(tag.to_owned());
        self.generation += 1;
        let generation = self.generation;
        self.catalog = Catalog::Loading {
            query: tag.to_owned(),
        };
        self.item_sizes = catalog::item_sizes(0);
        cx.notify();

        let registry = self.registry.clone();
        let task = cx
            .background_executor()
            .spawn(async move { catalog::search_tag(tag.to_owned(), &registry) });
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            let _ = this.update(cx, |shell: &mut Shell, cx| {
                if shell.generation != generation {
                    return;
                }
                if !outcome.failures.is_empty() {
                    shell.catalog = Catalog::Failed {
                        query: outcome.query,
                        message: outcome
                            .failures
                            .iter()
                            .map(|failure| format!("{}: {}", failure.label, failure.message))
                            .collect::<Vec<_>>()
                            .join(" · "),
                    };
                    cx.notify();
                    return;
                }
                shell.item_sizes = catalog::item_sizes(outcome.apps.len());
                shell.list_scroll.scroll_to_item(0, ScrollStrategy::Top);
                shell.catalog = Catalog::Ready {
                    query: outcome.query,
                    apps: outcome.apps,
                    failures: Vec::new(),
                    cached_at: None,
                };
                shell.refresh_visible();
                shell.selected = None;
                cx.notify();
            });
        })
        .detach();
    }

    /// Submits the current query; only the newest submission may update the pane.
    fn search_now(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value().trim().to_owned();
        if query.is_empty() {
            return;
        }
        // A search belongs to Discover: run from another section it would do
        // invisible work and then hand the keys to a list that is not rendered.
        if self.section != Section::Discover {
            self.section = Section::Discover;
            self.close_details(cx);
        }
        self.curated = None;
        self.curated_skipped = None;
        self.tag = None;
        self.generation += 1;
        let generation = self.generation;
        self.catalog = Catalog::Loading {
            query: query.clone(),
        };
        self.item_sizes = catalog::item_sizes(0);
        cx.notify();

        let registry = self.registry.clone();
        let started = std::time::Instant::now();
        let task = cx
            .background_executor()
            .spawn(async move { catalog::search(query, &registry) });
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            let _ = this.update(cx, |shell: &mut Shell, cx| {
                if shell.generation != generation {
                    return;
                }
                crate::diagnostics::record("search", started.elapsed().as_millis());
                let cached = shell.cache.cached_search(&outcome.query);
                let query = outcome.query.clone();
                match search_display(outcome, cached) {
                    SearchDisplay::Results {
                        apps,
                        failures,
                        cached_at,
                    } => {
                        // Only a coherent, complete snapshot may replace the cache: a partial
                        // result would silently drop the offerings of the failed sources.
                        if cached_at.is_none() && failures.is_empty() && !apps.is_empty() {
                            shell.cache.record_search(&query, now_unix(), &apps);
                            shell.persist_cache(cx);
                        }
                        shell.item_sizes = catalog::item_sizes(apps.len());
                        shell.list_scroll.scroll_to_item(0, ScrollStrategy::Top);
                        shell.catalog = Catalog::Ready {
                            query,
                            apps,
                            failures,
                            cached_at,
                        };
                        shell.refresh_visible();
                        shell.selected = None;
                    }
                    SearchDisplay::Failed(message) => {
                        shell.catalog = Catalog::Failed { query, message };
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_section(&mut self, section: Section, cx: &mut Context<Self>) {
        if self.section == section {
            return;
        }
        self.section = section;
        if section != Section::Discover {
            self.close_details(cx);
        }
        if section == Section::Library {
            if matches!(self.library, Library::Idle) {
                self.load_library(cx);
            }
            // The "With updates" filter can only be truthful once the update
            // check has answered, so run the read-only check alongside.
            if matches!(self.updates, Updates::Idle) {
                self.load_updates(cx);
            }
        }
        if section == Section::Updates {
            self.load_updates(cx);
        }
        if section == Section::Tasks && matches!(self.tasks, Tasks::Idle) {
            self.load_tasks(cx);
        }
        cx.notify();
    }

    /// Providers this machine can actually use right now.
    ///
    /// While the probe is still running nothing is filtered out: hiding rows for
    /// an unread status would be a claim Arca has not verified.
    fn ready_providers(&self) -> Vec<ProviderKind> {
        match &self.health {
            Health::Probing => vec![
                ProviderKind::Winget,
                ProviderKind::MsStore,
                ProviderKind::Scoop,
            ],
            Health::Known(statuses) => statuses
                .iter()
                .filter(|status| matches!(status.health, ProviderHealth::Ready { .. }))
                .map(|status| status.provider)
                .collect(),
        }
    }

    fn refresh_visible(&mut self) {
        let indices = match &self.catalog {
            Catalog::Ready { apps, .. } => apps
                .iter()
                .enumerate()
                .filter(|(_, app)| {
                    self.source_filter.is_none_or(|provider| {
                        app.refs()
                            .iter()
                            .any(|package| package.provider == provider)
                    })
                })
                .map(|(index, _)| index)
                .collect::<Vec<usize>>(),
            _ => Vec::new(),
        };
        self.visible = Rc::new(indices);
        // The list geometry depends only on the visible count, so it is built
        // here rather than on every frame.
    }

    fn set_source_filter(&mut self, filter: Option<ProviderKind>, cx: &mut Context<Self>) {
        if self.source_filter == filter {
            return;
        }
        self.source_filter = filter;
        self.refresh_visible();
        self.selected = None;
        self.list_scroll
            .scroll_to_item(0, gpui_kit::ScrollStrategy::Top);
        cx.notify();
    }

    fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.visible.is_empty() {
            return;
        }
        self.selected = advance_selection(self.selected, self.visible.len(), delta);
        if let Some(position) = self.selected {
            self.list_scroll
                .scroll_to_item(position, ScrollStrategy::Top);
        }
        cx.notify();
    }

    fn activate_selection(&mut self, cx: &mut Context<Self>) {
        let Some(position) = self.selected else {
            return;
        };
        let Some(original) = self.visible.get(position).copied() else {
            return;
        };
        self.open_details(original, cx);
    }

    fn source_filter_buttons(&self, cx: &mut Context<Self>) -> AnyElement {
        let filters = [
            ("source-filter-all", "All sources", None),
            ("source-filter-winget", "WinGet", Some(ProviderKind::Winget)),
            (
                "source-filter-msstore",
                "Store",
                Some(ProviderKind::MsStore),
            ),
            ("source-filter-scoop", "Scoop", Some(ProviderKind::Scoop)),
        ];
        h_flex()
            .gap_1()
            .children(filters.into_iter().map(|(id, label, filter)| {
                let mut button = Button::new(id).small().label(self.t(label));
                button = if self.source_filter == filter {
                    button.primary()
                } else {
                    button.ghost()
                };
                button.on_click(cx.listener(
                    move |this: &mut Shell,
                          _: &ClickEvent,
                          _: &mut Window,
                          cx: &mut Context<Shell>| {
                        this.set_source_filter(filter, cx);
                    },
                ))
            }))
            .into_any_element()
    }

    /// Stable key for a per-app source preference: the mapped canonical
    /// identity when one exists, otherwise the exact source-qualified package.
    fn override_key(&self, package: &PackageRef) -> String {
        self.registry
            .override_key_for(package)
            .map(|key| key.as_str().to_owned())
            .unwrap_or_else(|| {
                format!(
                    "{}|{}|{}",
                    package.provider.as_str(),
                    package.source.as_str(),
                    package.id.as_str()
                )
            })
    }

    fn prefer_source(&mut self, package: &PackageRef, cx: &mut Context<Self>) {
        let key = self.override_key(package);
        if self
            .preferences
            .set_per_app_override(&key, SourceKey::of(package))
            .is_ok()
        {
            self.persist_preferences(cx);
        }
        cx.notify();
    }

    fn clear_source_preference(&mut self, package: &PackageRef, cx: &mut Context<Self>) {
        let key = self.override_key(package);
        if self.preferences.clear_per_app_override(&key) {
            self.persist_preferences(cx);
        }
        cx.notify();
    }

    /// Opens the detail pane for one result row and loads its source details.
    fn open_details(&mut self, index: usize, cx: &mut Context<Self>) {
        let Catalog::Ready { apps, .. } = &self.catalog else {
            return;
        };
        let Some(app) = apps.get(index).cloned() else {
            return;
        };
        let Some(first) = app.refs().first() else {
            return;
        };
        let key = self.override_key(first);
        let per_app = self.preferences.per_app_override(&key).cloned();
        let package = match select(
            app.refs(),
            self.preferences.source_priority(),
            None,
            per_app.as_ref(),
        ) {
            Selection::Selected(package) => package.clone(),
            Selection::NeedsChoice { reason } => {
                self.detail_generation += 1;
                self.detail = Detail::ChoiceNeeded {
                    app: app.clone(),
                    reason,
                };
                self.action = Action::None;
                cx.notify();
                return;
            }
        };

        self.load_details(package, cx);
    }

    /// Loads source details for one exact offering, chosen explicitly by the user.
    fn choose_offering(&mut self, index: usize, cx: &mut Context<Self>) {
        let Detail::ChoiceNeeded { app, .. } = &self.detail else {
            return;
        };
        let Some(package) = app.refs().get(index).cloned() else {
            return;
        };
        self.load_details(package, cx);
    }

    fn load_details(&mut self, package: PackageRef, cx: &mut Context<Self>) {
        self.detail_generation += 1;
        let generation = self.detail_generation;
        self.detail = Detail::Loading {
            package: package.clone(),
        };
        self.action = Action::None;
        // The action depends on whether this exact package is installed, and
        // the inventory is loaded lazily; opening details must not wait for the
        // Library section to have been visited.
        if matches!(self.library, Library::Idle) {
            self.load_library(cx);
        }
        cx.notify();

        let task = cx
            .background_executor()
            .spawn(async move { catalog::details(package) });
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            let _ = this.update(cx, |shell: &mut Shell, cx| {
                if shell.detail_generation != generation {
                    return;
                }
                shell.detail = match outcome.result {
                    Ok(details) => {
                        let capabilities = Source::capabilities_for(details.package.provider);
                        Detail::Ready {
                            details: Box::new(details),
                            capabilities,
                        }
                    }
                    Err(error) => Detail::Failed {
                        message: error.to_string(),
                    },
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// The line shown when this Windows build is older than the tested one.
    fn unsupported_build_notice(&self) -> Option<String> {
        let version = crate::windows_version::current()?;
        if crate::windows_version::is_supported(Some(version)) {
            return None;
        }
        Some(i18n::fill(
            self.t("This build of Windows is {build}; Arca is tested on {minimum} and newer, so parts of it may not work."),
            &[
                ("build", &version.build.to_string()),
                (
                    "minimum",
                    &crate::windows_version::MINIMUM_BUILD.to_string(),
                ),
            ],
        ))
    }

    /// Translates one static interface string into the selected language.
    fn t(&self, english: &'static str) -> &'static str {
        i18n::tr(self.language, english)
    }

    /// Translates a count's template, choosing the singular for one.
    fn tn(&self, singular: &'static str, many: &'static str, count: usize) -> &'static str {
        i18n::plural(self.language, singular, many, count)
    }

    /// Translates one audit record's state, falling back to unknown values.
    fn task_state<'a>(&'a self, state: &'a str) -> &'a str {
        match state {
            "queued" => self.t("queued"),
            "waiting" => self.t("waiting"),
            "running" => self.t("running"),
            "succeeded" => self.t("succeeded"),
            "failed" => self.t("failed"),
            "canceled" => self.t("canceled"),
            "unverified" => self.t("unverified"),
            other => other,
        }
    }

    /// Translates one audit record's message when it is a known skip reason;
    /// provider diagnostics pass through unchanged.
    fn task_message(&self, message: &str) -> String {
        match message {
            "Automatic installation is off." => self.t("Automatic installation is off."),
            "This app is excluded from automatic updates." => {
                self.t("This app is excluded from automatic updates.")
            }
            "Outside the maintenance window." => self.t("Outside the maintenance window."),
            "The source reports no update." => self.t("The source reports no update."),
            "The installer needs an interactive answer." => {
                self.t("The installer needs an interactive answer.")
            }
            "The update needs an elevation prompt." => {
                self.t("The update needs an elevation prompt.")
            }
            "New source terms need the user's consent." => {
                self.t("New source terms need the user's consent.")
            }
            "The app must be closed first." => self.t("The app must be closed first."),
            "Arca cannot verify which manager owns this installation." => {
                self.t("Arca cannot verify which manager owns this installation.")
            }
            "Arca cannot tell whether this update needs a prompt." => {
                self.t("Arca cannot tell whether this update needs a prompt.")
            }
            "dry run: the provider was not asked to update" => {
                self.t("dry run: the provider was not asked to update")
            }
            _ => return message.to_owned(),
        }
        .to_owned()
    }

    /// Switches the interface language and persists the choice.
    fn set_language(&mut self, language: Language, cx: &mut Context<Self>) {
        self.language = language;
        self.preferences.set_language(language);
        self.persist_preferences(cx);
        cx.notify();
    }

    fn close_details(&mut self, cx: &mut Context<Self>) {
        self.restore_focus = true;
        self.detail_generation += 1;
        self.detail = Detail::Closed;
        // A running operation keeps its card: it still describes something the
        // device is doing, and the completion needs an owner to report to.
        if !matches!(self.action, Action::Running { .. }) {
            self.action = Action::None;
        }
        cx.notify();
    }

    /// Shows the exact request and its consequences before anything runs.
    fn start_operation(
        &mut self,
        kind: OperationKind,
        package: &PackageRef,
        version: Option<String>,
        scope: InstallScope,
        offered_version: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.action = Action::Confirming {
            request: OperationRequest {
                kind,
                target: package.clone(),
                version,
                scope,
            },
            offered_version,
        };
        cx.notify();
    }

    fn start_install(&mut self, cx: &mut Context<Self>) {
        let Detail::Ready { details, .. } = &self.detail else {
            return;
        };
        let package = details.package.clone();
        let version = details.version.clone();
        // The card promises the version the source offered, so the request asks
        // for exactly that one — but only where the manager accepts a version.
        // Scoop takes none, so its request stays unpinned and the card says the
        // bucket decides when the command runs.
        let pinned = arca_providers::declared_capabilities(package.provider).version_pinning;
        self.start_operation(
            OperationKind::Install,
            &package,
            if pinned { version.clone() } else { None },
            InstallScope::Unknown,
            version,
            cx,
        );
    }

    /// The observed installation for this exact package, when the Library has
    /// one. A search result that is already installed is updated, never
    /// installed a second time.
    fn installed_for(&self, package: &PackageRef) -> Option<InstalledInstance> {
        let Library::Ready { instances, .. } = &self.library else {
            return None;
        };
        installed_in(instances, package).cloned()
    }

    fn start_update(&mut self, cx: &mut Context<Self>) {
        let Detail::Ready { details, .. } = &self.detail else {
            return;
        };
        let Some(installed) = self.installed_for(&details.package) else {
            return;
        };
        let package = details.package.clone();
        let version = details.version.clone();
        // The card says "offers <version>"; the request must carry it so the
        // preview shows `--version` and reconciliation rejects a different one.
        self.start_operation(
            OperationKind::Update,
            &package,
            version.clone(),
            installed.scope,
            version,
            cx,
        );
    }

    fn cancel_action(&mut self, cx: &mut Context<Self>) {
        self.action = Action::None;
        cx.notify();
    }

    /// Executes exactly one consented operation off the UI thread.
    fn confirm_action(&mut self, cx: &mut Context<Self>) {
        let Action::Confirming { request, .. } = &self.action else {
            return;
        };
        let request = request.clone();
        self.action_generation += 1;
        let generation = self.action_generation;
        self.action = Action::Running {
            request: request.clone(),
            generation,
        };
        cx.notify();

        let busy = self
            .t("Another maintenance operation is already running. Try again after it finishes.")
            .to_owned();
        let task = cx.background_executor().spawn(async move {
            let paths = PassPaths::discover().map_err(|error| error.to_string())?;
            let claim = arca_runtime::acquire_mutation_lock(&paths)
                .map_err(|error| error.to_string())?
                .ok_or(busy)?;
            let provider =
                Source::for_kind(request.target.provider).map_err(|error| error.to_string())?;
            let consent = Consent::grant(&request);
            let outcome = OperationService::new(provider)
                .execute(&request, &consent)
                .map_err(|error| error.to_string());
            drop(claim);
            outcome
        });
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            let _ = this.update(cx, |shell: &mut Shell, cx| {
                // Closing the window's detail pane, opening another one or
                // starting a second operation all move the state on; a late
                // completion must not speak for the operation now shown.
                if !matches!(shell.action, Action::Running { request: _, generation: current } if current == generation)
                {
                    return;
                }
                shell.action = Action::Finished { outcome };
                // Re-read the device now: the detail pane and the visible list
                // must stop offering the operation that just ran. A list that
                // is on screen reloads right away; otherwise it reloads when
                // the section is next opened.
                let (library, updates) = lists_to_reload(shell.section);
                if library {
                    shell.load_library(cx);
                }
                if updates {
                    shell.load_updates(cx);
                } else {
                    shell.updates = Updates::Idle;
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn dismiss_action(&mut self, cx: &mut Context<Self>) {
        self.action = Action::None;
        cx.notify();
    }

    /// Runs the shared maintenance pass in dry-run mode: it records what the
    /// policy would do without asking any provider to mutate the device.
    fn run_dry_pass(&mut self, cx: &mut Context<Self>) {
        self.pass_note = Some(self.t("Running a dry maintenance pass…").to_owned());
        cx.notify();
        let already_running = self.t("Another Arca process is already running a pass.");
        let disabled = self.t("Automatic installation is off, so the pass recorded nothing.");
        let ran_template = self.t("{planned} planned, {executed} executed (dry run).");
        let failed_template = self.t("Pass failed: {error}");
        let could_not_run_template = self.t("Pass could not run: {error}");
        let task = cx.background_executor().spawn(async move {
            let paths = PassPaths::discover().map_err(|error| error.to_string())?;
            let report =
                arca_runtime::run_pass_at(arca_runtime::WorkerOptions { dry_run: true }, &paths);
            Ok::<_, String>(match report.outcome {
                arca_runtime::PassOutcome::AlreadyRunning => already_running.to_owned(),
                arca_runtime::PassOutcome::Disabled => disabled.to_owned(),
                arca_runtime::PassOutcome::Ran(rows) => i18n::fill(
                    ran_template,
                    &[
                        ("planned", &rows.len().to_string()),
                        ("executed", &report.executed.len().to_string()),
                    ],
                ),
                arca_runtime::PassOutcome::Failed(error) => {
                    i18n::fill(failed_template, &[("error", &error)])
                }
            })
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |shell: &mut Shell, cx| {
                shell.pass_note = Some(match result {
                    Ok(note) => note,
                    Err(error) => i18n::fill(could_not_run_template, &[("error", &error)]),
                });
                shell.load_tasks(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Reads the append-only audit log so past decisions stay visible.
    fn load_tasks(&mut self, cx: &mut Context<Self>) {
        self.tasks = Tasks::Loading;
        let generation = self.tasks_generation.begin();
        cx.notify();
        let read = cx.background_executor().spawn(async move {
            PassPaths::discover()
                .map_err(|error| error.to_string())
                .and_then(|paths| paths.audit.records().map_err(|error| error.to_string()))
        });
        cx.spawn(async move |this, cx| {
            let loaded = read.await;
            let _ = this
                .update(cx, |shell: &mut Shell, cx| {
                    if !shell.tasks_generation.is_current(generation) {
                        return;
                    }
                    shell.tasks = match loaded {
                        Ok(mut records) => {
                            records.reverse();
                            records.truncate(50);
                            Tasks::Ready(records)
                        }
                        Err(message) => Tasks::Failed(message),
                    };
                    cx.notify();
                })
                .ok();
        })
        .detach();
    }

    fn load_library(&mut self, cx: &mut Context<Self>) {
        self.library = Library::Loading;
        let generation = self.library_generation.begin();
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async { catalog::installed() });
        cx.spawn(async move |this, cx| {
            let inventory = task.await;
            let _ = this.update(cx, |shell: &mut Shell, cx| {
                if !shell.library_generation.is_current(generation) {
                    return;
                }
                // Every source failing is the only case where an older
                // observation is more useful than the current one.
                let cached = (inventory.instances.is_empty() && !inventory.failures.is_empty())
                    .then(|| shell.cache.cached_inventory())
                    .flatten();
                if let Some(cached) = cached {
                    shell.library = Library::Ready {
                        instances: cached.instances,
                        cached_at: Some(cached.observed_at_unix),
                        failures: inventory.failures,
                    };
                    shell.refresh_library_rows();
                    shell.load_icons(cx);
                } else {
                    // Only a complete observation replaces the cache: a partial
                    // one would silently drop the rows of the failed source from
                    // the offline view.
                    if inventory.failures.is_empty() {
                        shell
                            .cache
                            .record_inventory(now_unix(), &inventory.instances);
                        shell.persist_cache(cx);
                    }
                    shell.library = Library::Ready {
                        instances: inventory.instances,
                        cached_at: None,
                        failures: inventory.failures,
                    };
                    shell.refresh_library_rows();
                    shell.load_icons(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn apply_appearance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dark = match self.appearance {
            Appearance::Dark => true,
            Appearance::Light => false,
            Appearance::System => matches!(
                window.appearance(),
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        };
        let changed = self.dark != dark;
        self.dark = dark;
        if changed {
            Theme::change(
                if dark {
                    ThemeMode::Dark
                } else {
                    ThemeMode::Light
                },
                None,
                cx,
            );
            self.apply_surface_tint(window, cx);
        }
        cx.notify();
    }

    fn set_appearance(
        &mut self,
        appearance: Appearance,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.appearance == appearance {
            return;
        }
        self.appearance = appearance;
        self.preferences.set_appearance(appearance);
        self.persist_preferences(cx);
        self.apply_appearance(window, cx);
    }

    /// Applies the closed-window mode, creating or removing the tray icon.
    fn apply_closed_window(&mut self, mode: ClosedWindowMode, cx: &mut Context<Self>) {
        self.closed_window = mode;
        if mode != ClosedWindowMode::Tray {
            self.tray = None;
            return;
        }
        if self.tray.is_some() {
            return;
        }
        let mut receiver = None;
        match Tray::start(
            &mut receiver,
            crate::tray::Labels::for_language(self.language),
        ) {
            Ok(tray) => {
                self.tray = Some(tray);
                self.settings_note = Some(
                    self.t("Closing the window keeps Arca in the notification area.")
                        .to_owned(),
                );
                if let Some(receiver) = receiver {
                    cx.spawn(async move |_this, cx| {
                        loop {
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(250))
                                .await;
                            while let Ok(command) = receiver.try_recv() {
                                match command {
                                    TrayCommand::Open => tray::show_main_window(),
                                    TrayCommand::Quit => {
                                        cx.update(|cx| cx.quit());
                                        return;
                                    }
                                }
                            }
                        }
                    })
                    .detach();
                }
            }
            Err(error) => {
                self.settings_note = Some(i18n::fill(
                    self.t("The notification-area icon could not start: {message}"),
                    &[("message", &error.to_string())],
                ));
            }
        }
    }

    fn set_closed_window(&mut self, mode: ClosedWindowMode, cx: &mut Context<Self>) {
        if self.closed_window == mode {
            return;
        }
        self.preferences.set_closed_window(mode);
        self.persist_preferences(cx);
        self.apply_closed_window(mode, cx);
        if mode == ClosedWindowMode::Scheduler {
            self.refresh_scheduler(cx);
        }
        cx.notify();
    }

    /// The task Arca would register for the current worker path and window.
    fn scheduler_registration(&self) -> Option<arca_runtime::TaskRegistration> {
        let worker = std::env::current_exe().ok()?;
        arca_runtime::TaskRegistration::new(
            &worker,
            self.preferences.update_policy().window().start_minute(),
        )
        .ok()
    }

    /// Reads Arca's task off the UI thread; the machine is the only source of truth.
    fn refresh_scheduler(&mut self, cx: &mut Context<Self>) {
        self.scheduler = SchedulerState::Reading;
        let generation = self.scheduler_generation.begin();
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async { arca_runtime::query_task(&arca_providers::SystemCommandRunner) });
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            let _ = this.update(cx, |shell: &mut Shell, cx| {
                if !shell.scheduler_generation.is_current(generation) {
                    return;
                }
                shell.scheduler = match outcome {
                    arca_runtime::TaskQuery::Registered(task) => SchedulerState::Registered(task),
                    arca_runtime::TaskQuery::Missing => SchedulerState::Missing,
                    arca_runtime::TaskQuery::Unknown(message) => SchedulerState::Failed(message),
                };
                // Selecting Scheduled without a task would silently do nothing
                // while the window is closed, so say so once.
                if shell.scheduler_note.is_none()
                    && shell.closed_window == ClosedWindowMode::Scheduler
                    && matches!(shell.scheduler, SchedulerState::Missing)
                {
                    shell.scheduler_note = Some(
                        shell
                            .t("Scheduled mode is selected, but no task is registered yet; nothing runs while Arca is closed.")
                            .to_owned(),
                    );
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks the user to confirm one scheduled-task change before anything runs.
    fn ask_scheduler(&mut self, intent: SchedulerIntent, cx: &mut Context<Self>) {
        self.scheduler_intent = Some(intent);
        self.scheduler_note = None;
        cx.notify();
    }

    fn cancel_scheduler(&mut self, cx: &mut Context<Self>) {
        self.scheduler_intent = None;
        cx.notify();
    }

    /// Applies the confirmed scheduled-task change, then re-reads the machine.
    fn apply_scheduler(&mut self, intent: SchedulerIntent, cx: &mut Context<Self>) {
        self.scheduler_intent = None;
        let Some(registration) = self.scheduler_registration() else {
            self.scheduler_note = Some(
                self.t("The worker path could not be resolved, so no task was changed.")
                    .to_owned(),
            );
            cx.notify();
            return;
        };
        self.scheduler = SchedulerState::Reading;
        let generation = self.scheduler_generation.begin();
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let runner = arca_providers::SystemCommandRunner;
            match intent {
                SchedulerIntent::Register => {
                    arca_runtime::create_task(&runner, &registration).map(|_| ())
                }
                SchedulerIntent::Remove => arca_runtime::remove_task(&runner),
            }
        });
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            let _ = this.update(cx, |shell: &mut Shell, cx| {
                if !shell.scheduler_generation.is_current(generation) {
                    return;
                }
                shell.scheduler_note = Some(match outcome {
                    Ok(()) => shell
                        .t(match intent {
                            SchedulerIntent::Register => {
                                "Task Scheduler accepted the registration."
                            }
                            SchedulerIntent::Remove => "Arca's scheduled task was removed.",
                        })
                        .to_owned(),
                    Err(error) => i18n::fill(
                        shell.t("Task Scheduler refused the request: {message}"),
                        &[("message", &error.to_string())],
                    ),
                });
                shell.refresh_scheduler(cx);
            });
        })
        .detach();
    }

    /// What the machine says about Arca's task, in one honest line.
    fn scheduler_status_line(&self) -> String {
        match &self.scheduler {
            SchedulerState::Idle => self
                .t("Arca has not read the scheduled task yet.")
                .to_owned(),
            SchedulerState::Reading => self.t("Reading Arca's scheduled task…").to_owned(),
            SchedulerState::Missing => self
                .t("No Arca task is registered in Task Scheduler.")
                .to_owned(),
            SchedulerState::Registered(task) => {
                let matches_worker = self
                    .scheduler_registration()
                    .map(|registration| task.runs(&registration))
                    .unwrap_or(false);
                let command = task.command().unwrap_or("");
                let boundary = task.start_boundary().unwrap_or("");
                if matches_worker {
                    i18n::fill(
                        self.t("Registered: {command} runs the worker at {time}."),
                        &[("command", command), ("time", boundary)],
                    )
                } else {
                    i18n::fill(
                        self.t("A task using Arca's name runs another program ({command}); Arca will not change it."),
                        &[("command", command)],
                    )
                }
            }
            SchedulerState::Failed(message) => i18n::fill(
                self.t("Task Scheduler could not be read: {message}"),
                &[("message", message)],
            ),
        }
    }

    /// The exact `schtasks` invocation a confirmed change would run.
    ///
    /// The registration reads its settings from a document Arca writes for the
    /// call, so the preview names that document instead of pretending the
    /// command line carries them.
    fn scheduler_command_preview(&self, intent: SchedulerIntent) -> Option<String> {
        let args = match intent {
            SchedulerIntent::Register => self
                .scheduler_registration()?
                .create_args(std::path::Path::new("<Arca task document>")),
            SchedulerIntent::Remove => arca_runtime::delete_args(),
        };
        Some(format!("schtasks.exe {}", args.join(" ")))
    }

    /// What the task Arca would register actually asks Windows for.
    fn scheduler_terms(&self) -> Option<String> {
        let registration = self.scheduler_registration()?;
        Some(i18n::fill(
            self.t("Daily at {time} · starts after a missed run · runs on battery · stops after 2 hours"),
            &[("time", &registration.start_time())],
        ))
    }

    fn scheduler_controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let mut controls = v_flex().max_w(px(640.)).gap_2().child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(self.scheduler_status_line()),
        );
        if let Some(intent) = self.scheduler_intent {
            let command = self
                .scheduler_command_preview(intent)
                .unwrap_or_else(|| "schtasks.exe".to_owned());
            controls = controls
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(self.t("This changes this Windows account's Task Scheduler:")),
                )
                .child(
                    div()
                        .font_family("Consolas")
                        .text_xs()
                        .child(command),
                )
                .when(
                    intent == SchedulerIntent::Register,
                    |card| match self.scheduler_terms() {
                        Some(terms) => card.child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(terms),
                        ),
                        None => card,
                    },
                )
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("scheduler-confirm")
                                .small()
                                .primary()
                                .label(self.t("Confirm"))
                                .on_click(cx.listener(
                                    move |this: &mut Shell,
                                          _: &ClickEvent,
                                          _: &mut Window,
                                          cx: &mut Context<Shell>| {
                                        this.apply_scheduler(intent, cx);
                                    },
                                )),
                        )
                        .child(
                            Button::new("scheduler-cancel")
                                .small()
                                .ghost()
                                .label(self.t("Cancel"))
                                .on_click(cx.listener(
                                    |this: &mut Shell,
                                     _: &ClickEvent,
                                     _: &mut Window,
                                     cx: &mut Context<Shell>| {
                                        this.cancel_scheduler(cx);
                                    },
                                )),
                        ),
                );
        } else {
            let registered = matches!(self.scheduler, SchedulerState::Registered(_));
            let can_register = self.scheduler_registration().is_some();
            let mut row = h_flex().gap_2();
            if matches!(self.scheduler, SchedulerState::Idle) {
                row = row.child(
                    Button::new("scheduler-check")
                        .small()
                        .ghost()
                        .label(self.t("Check the task"))
                        .on_click(cx.listener(
                            |this: &mut Shell,
                             _: &ClickEvent,
                             _: &mut Window,
                             cx: &mut Context<Shell>| {
                                this.refresh_scheduler(cx);
                            },
                        )),
                );
            }
            if can_register {
                row = row.child(
                    Button::new("scheduler-register")
                        .small()
                        .when(
                            self.closed_window == ClosedWindowMode::Scheduler,
                            |button| button.primary(),
                        )
                        .when(
                            self.closed_window != ClosedWindowMode::Scheduler,
                            |button| button.ghost(),
                        )
                        .label(if registered {
                            self.t("Replace the registered task")
                        } else {
                            self.t("Register scheduled updates")
                        })
                        .on_click(cx.listener(
                            |this: &mut Shell,
                             _: &ClickEvent,
                             _: &mut Window,
                             cx: &mut Context<Shell>| {
                                this.ask_scheduler(SchedulerIntent::Register, cx);
                            },
                        )),
                );
            } else {
                row = row.child(div().text_xs().text_color(theme.muted_foreground).child(
                    self.t("The worker path could not be resolved, so no task can be registered."),
                ));
            }
            if registered {
                row = row.child(
                    Button::new("scheduler-remove")
                        .small()
                        .ghost()
                        .label(self.t("Remove the task"))
                        .on_click(cx.listener(
                            |this: &mut Shell,
                             _: &ClickEvent,
                             _: &mut Window,
                             cx: &mut Context<Shell>| {
                                this.ask_scheduler(SchedulerIntent::Remove, cx);
                            },
                        )),
                );
            }
            controls = controls.child(row);
        }
        if let Some(note) = &self.scheduler_note {
            controls = controls.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(note.clone()),
            );
        }
        controls.into_any_element()
    }

    fn appearance_button(
        &self,
        id: &'static str,
        label: &'static str,
        choice: Appearance,
        cx: &mut Context<Self>,
    ) -> Button {
        let active = self.appearance == choice;
        let mut button = Button::new(id).small().label(self.t(label));
        if active {
            button = button.primary();
        } else {
            button = button.ghost();
        }
        button.on_click(cx.listener(
            move |this: &mut Shell,
                  _: &ClickEvent,
                  window: &mut Window,
                  cx: &mut Context<Shell>| {
                this.set_appearance(choice, window, cx);
            },
        ))
    }

    fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = if self.dark {
            Appearance::Light
        } else {
            Appearance::Dark
        };
        self.set_appearance(next, window, cx);
    }

    fn set_material(&mut self, material: Material, window: &mut Window, cx: &mut Context<Self>) {
        if self.material == material {
            return;
        }
        self.material = material;
        window.set_background_appearance(material.appearance());
        self.apply_surface_tint(window, cx);
        cx.notify();
    }

    /// Paints the window surface through the base `Root`.
    ///
    /// The component root plugin fills the whole window with opaque
    /// `tokens.background`; overriding that in Root's own style is what lets a
    /// translucent material show the DWM backdrop beneath the shell. The
    /// Root entity is created after this view, so it is only touched from
    /// event handlers, never from `Shell::new`.
    fn apply_surface_tint(&self, window: &mut Window, cx: &mut Context<Self>) {
        let tint = cx.theme().background.opacity(self.material.root_opacity());
        gpui_kit::base::Root::update(window, cx, |root, _, _| {
            root.style().refine(&StyleRefinement::default().bg(tint));
        });
    }

    fn render_sidebar(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let brand = h_flex()
            .gap_2()
            .items_center()
            .child(Icon::new(IconName::Store).text_color(theme.primary))
            .when(!self.collapsed, |brand| {
                brand.child(
                    v_flex()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(self.t("Arca")),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(self.t("Early preview")),
                        ),
                )
            });

        let browse = SidebarGroup::new(self.t("Browse")).child(
            SidebarMenu::new().children(
                [Section::Discover, Section::Library, Section::Updates]
                    .map(|section| nav_item(section, self.section == section, self.language, cx)),
            ),
        );
        let manage = SidebarGroup::new(self.t("Manage")).child(
            SidebarMenu::new().children(
                [Section::Tasks, Section::Settings]
                    .map(|section| nav_item(section, self.section == section, self.language, cx)),
            ),
        );

        let footer = v_flex().w_full().gap_3().when(!self.collapsed, |footer| {
            footer
                .child(
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(self.t("Appearance")),
                        )
                        .child(
                            h_flex()
                                .gap_1()
                                .child(self.appearance_button(
                                    "appearance-system",
                                    "System",
                                    Appearance::System,
                                    cx,
                                ))
                                .child(self.appearance_button(
                                    "appearance-light",
                                    "Light",
                                    Appearance::Light,
                                    cx,
                                ))
                                .child(self.appearance_button(
                                    "appearance-dark",
                                    "Dark",
                                    Appearance::Dark,
                                    cx,
                                )),
                        ),
                )
                .child(
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(self.t("Window material")),
                        )
                        .child(h_flex().gap_1().children(Material::ALL.map(|material| {
                            Button::new(format!("material-{}", material.key()))
                                    .label(self.t(material.label()))
                                    .small()
                                    .when(material == self.material, |button| button.primary())
                                    .when(material != self.material, |button| button.ghost())
                                    .on_click(cx.listener(
                                        move |this: &mut Shell,
                                              _: &ClickEvent,
                                              window: &mut Window,
                                              cx: &mut Context<Shell>| {
                                            this.set_material(material, window, cx);
                                        },
                                    ))
                        }))),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(self.t("WinGet installs, updates and removes software. Scoop installs and removes. The Store installs only.")),
                )
        });

        Sidebar::new("sidebar")
            .collapsed(self.collapsed)
            .bg(theme
                .tokens
                .sidebar
                .opacity(self.material.sidebar_opacity()))
            .header(brand)
            .child(browse)
            .child(manage)
            .footer(footer)
    }

    /// Rebuilds the exact-identity registry from the bundled and local groups.
    fn rebuild_identity_registry(&mut self) {
        let mut registry = IdentityRegistry::new(arca_core::COMMUNITY_MAPPINGS_VERSION);
        let mut warning = None;
        if let Err(error) = registry.apply_groups(&self.bundled_mappings, false) {
            warning = Some(i18n::fill(
                self.t("Bundled identity mappings were not applied: {error}"),
                &[("error", &error.to_string())],
            ));
            registry = IdentityRegistry::new(arca_core::COMMUNITY_MAPPINGS_VERSION);
        }
        if !self.local_mappings.is_empty()
            && let Err(error) = registry.apply_groups(&self.local_mappings, true)
        {
            warning = Some(i18n::fill(
                self.t("Local identity mappings were not applied: {error}"),
                &[("error", &error.to_string())],
            ));
            self.local_mappings.clear();
            registry = IdentityRegistry::new(arca_core::COMMUNITY_MAPPINGS_VERSION);
            let _ = registry.apply_groups(&self.bundled_mappings, false);
        }
        self.registry = registry;
        self.mapping_warning = warning;
    }

    /// Deletes the local mapping file and reloads the bundled mappings.
    fn reset_local_mappings(&mut self, cx: &mut Context<Self>) {
        let Some(store) = self.mapping_store.clone() else {
            self.settings_note = Some(
                self.t("No user profile directory was found; local mappings cannot persist.")
                    .to_owned(),
            );
            cx.notify();
            return;
        };
        match store.reset() {
            Ok(()) => {
                self.local_mappings.clear();
                self.rebuild_identity_registry();
                self.settings_note = Some(self.t("Local identity mappings removed.").to_owned());
            }
            Err(error) => {
                self.settings_note = Some(i18n::fill(
                    self.t("Local identity mappings could not be reset: {warning}"),
                    &[("warning", &error.to_string())],
                ));
            }
        }
        // Regrouping needs the ungrouped provider results, so re-run the
        // current search instead of re-merging already-merged apps.
        if self.search.read(cx).value().trim().is_empty() {
            self.refresh_visible();
            cx.notify();
        } else {
            self.search_now(cx);
        }
    }

    /// Moves one source one slot up or down in the install-source priority.
    fn move_source_priority(&mut self, index: usize, delta: isize, cx: &mut Context<Self>) {
        let mut priority = self.preferences.source_priority().to_vec();
        let target = index as isize + delta;
        if target < 0 || target as usize >= priority.len() || index >= priority.len() {
            return;
        }
        priority.swap(index, target as usize);
        if self.preferences.set_source_priority(priority).is_ok() {
            self.persist_preferences(cx);
        }
        cx.notify();
    }

    /// Checks the sources for updates, then evaluates the automatic policy.
    fn load_updates(&mut self, cx: &mut Context<Self>) {
        self.updates = Updates::Loading;
        let generation = self.updates_generation.begin();
        cx.notify();
        let task = cx.background_executor().spawn(async { catalog::updates() });
        cx.spawn(async move |this, cx| {
            let sources = task.await;
            let _ = this.update(cx, |shell: &mut Shell, cx| {
                if !shell.updates_generation.is_current(generation) {
                    return;
                }
                let mut rows = Vec::new();
                let mut failures = Vec::new();
                for source in sources {
                    match source.result {
                        Ok(updates) => {
                            for update in updates {
                                let decision = shell.preferences.update_policy().evaluate(
                                    &update.instance,
                                    Some(&update.available_version),
                                    clock::minute_of_day(),
                                    UpdateInteractions::default(),
                                );
                                rows.push(UpdateRow { update, decision });
                            }
                        }
                        Err(error) => failures.push(format!("{}: {error}", source.label)),
                    }
                }
                rows.sort_by(|left, right| {
                    left.update
                        .instance
                        .package
                        .id
                        .as_str()
                        .cmp(right.update.instance.package.id.as_str())
                });
                shell.updates_warning = if failures.is_empty() {
                    None
                } else {
                    Some(i18n::fill(
                        shell.t("Update check incomplete: {message}"),
                        &[("message", &failures.join("; "))],
                    ))
                };
                shell.updates = if rows.is_empty() && !failures.is_empty() {
                    Updates::Failed(failures.join("; "))
                } else {
                    Updates::Ready(rows)
                };
                // The Library filter and its update badges read the same list.
                shell.refresh_library_rows();
                shell.load_icons(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_exclusion(&mut self, target: UpdateTarget, cx: &mut Context<Self>) {
        let policy = self.preferences.update_policy_mut();
        if policy.is_excluded(&target) {
            policy.include(&target);
        } else {
            policy.exclude(target);
        }
        if let Some(store) = &self.preference_store {
            let _ = store.save(&self.preferences);
        }
        self.reevaluate_updates();
        self.refresh_library_rows();
        cx.notify();
    }

    fn toggle_automatic_updates(&mut self, cx: &mut Context<Self>) {
        let enabled = !self.preferences.update_policy().automatic_install();
        self.preferences
            .update_policy_mut()
            .set_automatic_install(enabled);
        if let Some(store) = &self.preference_store {
            let _ = store.save(&self.preferences);
        }
        self.reevaluate_updates();
        cx.notify();
    }

    /// Shifts the maintenance window by whole hours, keeping its current length.
    fn shift_window(&mut self, delta_hours: i32, cx: &mut Context<Self>) {
        let window = self.preferences.update_policy().window();
        let Some((start, end)) =
            shifted_window(window.start_minute(), window.end_minute(), delta_hours)
        else {
            return;
        };
        let Some(window) = MaintenanceWindow::new(start, end) else {
            return;
        };
        self.preferences.update_policy_mut().set_window(window);
        if let Some(store) = &self.preference_store {
            let _ = store.save(&self.preferences);
        }
        self.reevaluate_updates();
        cx.notify();
    }

    /// Re-evaluates rows against the current policy without another network round.
    fn reevaluate_updates(&mut self) {
        if let Updates::Ready(rows) = &mut self.updates {
            for row in rows.iter_mut() {
                row.decision = self.preferences.update_policy().evaluate(
                    &row.update.instance,
                    Some(&row.update.available_version),
                    clock::minute_of_day(),
                    UpdateInteractions::default(),
                );
            }
        }
    }

    /// Saves preferences in the order they were changed.
    ///
    /// The file is a few kilobytes, so writing it inline costs less than a
    /// background save that could rename an older snapshot over a newer one
    /// (for example re-enabling automatic installation after the user turned it
    /// off).
    fn persist_preferences(&self, _cx: &mut Context<Self>) {
        let Some(store) = &self.preference_store else {
            return;
        };
        let _ = store.save(&self.preferences);
    }

    fn set_advanced_mode(&mut self, advanced: bool, cx: &mut Context<Self>) {
        self.preferences.set_advanced(advanced);
        self.persist_preferences(cx);
        cx.notify();
    }

    /// Drops every cached search and inventory snapshot from memory and disk.
    fn clear_cache(&mut self, cx: &mut Context<Self>) {
        self.cache = CatalogCache::default();
        self.persist_cache(cx);
        self.settings_note = Some(self.t("Offline cache cleared.").to_owned());
        cx.notify();
    }

    /// Builds the redacted diagnostics report for the current window state.
    ///
    /// Only counts, states and warnings are collected; package-manager output,
    /// command lines and environment values are never copied in, and
    /// `DiagnosticsReport::redact` strips the user-profile segment from paths.
    fn diagnostics_report(&self) -> DiagnosticsReport {
        let mut report = DiagnosticsReport {
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            os: crate::windows_version::describe(
                crate::windows_version::current(),
                std::env::consts::ARCH,
            ),
            sources: Vec::new(),
            metrics: Vec::new(),
            jobs: Vec::new(),
            notes: Vec::new(),
        };
        if let Health::Known(statuses) = &self.health {
            for status in statuses {
                let (state, version, detail) = match &status.health {
                    ProviderHealth::Ready { version } => ("ready", version.clone(), None),
                    ProviderHealth::Missing { guidance } => {
                        ("missing", None, Some(guidance.clone()))
                    }
                    ProviderHealth::Broken { reason } => ("broken", None, Some(reason.clone())),
                };
                report.sources.push(SourceReport {
                    provider: status.provider,
                    state: state.to_owned(),
                    version,
                    detail,
                });
            }
        }
        if let Catalog::Ready { apps, .. } = &self.catalog {
            report
                .metrics
                .push(("discover results".to_owned(), apps.len() as u64));
        }
        if let Library::Ready { instances, .. } = &self.library {
            report
                .metrics
                .push(("installed".to_owned(), instances.len() as u64));
        }
        if let Updates::Ready(rows) = &self.updates {
            report
                .metrics
                .push(("updates offered".to_owned(), rows.len() as u64));
        }
        if let Tasks::Ready(records) = &self.tasks {
            report
                .metrics
                .push(("audit records".to_owned(), records.len() as u64));
            report.jobs = records
                .iter()
                .map(|record| JobReport {
                    kind: record.kind.clone().unwrap_or_else(|| "decision".to_owned()),
                    target: format!("{}:{}:{}", record.provider, record.source, record.package),
                    state: record.state.clone(),
                })
                .collect();
        }
        for warning in [
            &self.mapping_warning,
            &self.preference_warning,
            &self.cache_warning,
            &self.updates_warning,
        ]
        .into_iter()
        .flatten()
        {
            report.notes.push(warning.clone());
        }
        if let Some(store) = &self.preference_store {
            report
                .notes
                .push(format!("preferences: {}", store.path().display()));
        }
        report.redact();
        report
    }

    /// Copies the diagnostics report and reports the result in Settings.
    fn copy_diagnostics(&mut self, cx: &mut Context<Self>) {
        let text = self.diagnostics_report().render();
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.settings_note = Some(self.t("Diagnostics copied to the clipboard.").to_owned());
        cx.notify();
    }

    /// Plans an update-all-eligible pass from the current observations.
    ///
    /// Returns `None` until both the inventory and the update list are known,
    /// because a plan over half-observed state would be misleading.
    fn update_plan(&self) -> Option<UpdatePlan> {
        let Library::Ready { instances, .. } = &self.library else {
            return None;
        };
        let Updates::Ready(rows) = &self.updates else {
            return None;
        };
        let key = PlanKey {
            instances: instances.len(),
            updates: rows.len(),
            minute: clock::minute_of_day(),
            policy: self.preferences.update_policy().clone(),
        };
        if let Some((cached, plan)) = self.plan_cache.borrow().as_ref()
            && *cached == key
        {
            return Some(plan.clone());
        }
        let updates: Vec<AvailableUpdate> = rows.iter().map(|row| row.update.clone()).collect();
        let plan = update_plan::plan(
            self.preferences.update_policy(),
            instances,
            &updates,
            u32::from(key.minute),
            &[],
        );
        *self.plan_cache.borrow_mut() = Some((key, plan.clone()));
        Some(plan)
    }

    fn persist_cache(&self, cx: &mut Context<Self>) {
        let Some(store) = self.cache_store.clone() else {
            return;
        };
        if !self.cache_spool.queue(self.cache.clone()) {
            // A writer is already running and will pick this snapshot up.
            return;
        }
        let spool = self.cache_spool.clone();
        cx.background_executor()
            .spawn(async move {
                loop {
                    while let Some(cache) = spool.take() {
                        let _ = store.save(&cache);
                    }
                    if !spool.finish() {
                        break;
                    }
                }
            })
            .detach();
    }

    fn status_line(&self) -> String {
        let t = |english| self.t(english);
        let source = match &self.health {
            Health::Probing => t("checking sources…").to_owned(),
            Health::Known(statuses) => statuses
                .iter()
                .map(|status| match &status.health {
                    ProviderHealth::Ready {
                        version: Some(version),
                    } => {
                        format!("{} {version}", status.label)
                    }
                    ProviderHealth::Ready { version: None } => status.label.to_owned(),
                    ProviderHealth::Missing { .. } => {
                        format!("{} {}", status.label, t("unavailable"))
                    }
                    ProviderHealth::Broken { .. } => format!("{} {}", status.label, t("broken")),
                })
                .collect::<Vec<_>>()
                .join(" · "),
        };
        let body = match self.section {
            Section::Discover => match &self.catalog {
                Catalog::Idle => t("Type a package name and press Enter.").to_owned(),
                Catalog::Loading { query } => {
                    i18n::fill(t("Searching \"{query}\"…"), &[("query", query)])
                }
                Catalog::Ready {
                    query,
                    apps,
                    failures,
                    cached_at,
                } => {
                    if let Some(tag) = &self.tag {
                        let packages = i18n::fill(
                            self.tn("{count} package", "{count} packages", apps.len()),
                            &[("count", &apps.len().to_string())],
                        );
                        return i18n::fill(
                            t(
                                "{source} · tag: {tag} · {packages} · the tag comes from the package's own manifest",
                            ),
                            &[("source", &source), ("tag", tag), ("packages", &packages)],
                        );
                    }
                    if let Some(title) = &self.curated {
                        let packages = i18n::fill(
                            self.tn("{count} package", "{count} packages", apps.len()),
                            &[("count", &apps.len().to_string())],
                        );
                        return i18n::fill(
                            t(
                                "{source} · curated: {title} · {packages} · editorial selection, not a popularity ranking{skipped}",
                            ),
                            &[
                                ("source", &source),
                                ("title", title),
                                ("packages", &packages),
                                ("skipped", self.curated_skipped.as_deref().unwrap_or("")),
                            ],
                        );
                    }
                    let unavailable = if failures.is_empty() {
                        String::new()
                    } else {
                        i18n::fill(
                            self.tn(
                                " · {count} source failed",
                                " · {count} sources failed",
                                failures.len(),
                            ),
                            &[("count", &failures.len().to_string())],
                        )
                    };
                    let cached = cached_at.map_or_else(String::new, |observed| {
                        i18n::fill(
                            t(" · offline: observed {age}"),
                            &[("age", &cache_age(self.language, now_unix(), observed))],
                        )
                    });
                    i18n::fill(
                        self.tn(
                            "{count} result for \"{query}\"{unavailable}{cached}",
                            "{count} results for \"{query}\"{unavailable}{cached}",
                            apps.len(),
                        ),
                        &[
                            ("count", &apps.len().to_string()),
                            ("query", query),
                            ("unavailable", &unavailable),
                            ("cached", &cached),
                        ],
                    )
                }
                Catalog::Failed { query, message } => i18n::fill(
                    t("Search for \"{query}\" failed: {message}"),
                    &[("query", query), ("message", message)],
                ),
            },
            Section::Library => match &self.library {
                Library::Idle | Library::Loading => t("Reading installed software…").to_owned(),
                Library::Ready {
                    instances,
                    cached_at,
                    failures,
                } => {
                    let cached = cached_at.map_or_else(String::new, |observed| {
                        i18n::fill(
                            t(" · offline: observed {age}"),
                            &[("age", &cache_age(self.language, now_unix(), observed))],
                        )
                    });
                    let unavailable = if failures.is_empty() {
                        String::new()
                    } else {
                        i18n::fill(
                            self.tn(
                                " · {count} source failed",
                                " · {count} sources failed",
                                failures.len(),
                            ),
                            &[("count", &failures.len().to_string())],
                        )
                    };
                    // The same index list the list view renders.
                    let visible = self.library_rows.len();
                    let count = if visible == instances.len() {
                        visible.to_string()
                    } else {
                        format!("{visible}/{}", instances.len())
                    };
                    i18n::fill(
                        self.tn(
                            "{count} installed package{unavailable}{cached}",
                            "{count} installed packages{unavailable}{cached}",
                            instances.len(),
                        ),
                        &[
                            ("count", &count),
                            ("unavailable", &unavailable),
                            ("cached", &cached),
                        ],
                    )
                }
            },
            Section::Updates => match &self.updates {
                Updates::Idle | Updates::Loading => {
                    t("Checking installed software for updates…").to_owned()
                }
                Updates::Ready(rows) => {
                    let policy = self.preferences.update_policy();
                    let automatic = if policy.automatic_install() {
                        let window = policy.window();
                        i18n::fill(
                            t("automatic installation on · {window}"),
                            &[(
                                "window",
                                &format!(
                                    "{:02}:{:02}–{:02}:{:02}",
                                    window.start_minute() / 60,
                                    window.start_minute() % 60,
                                    window.end_minute() / 60,
                                    window.end_minute() % 60
                                ),
                            )],
                        )
                    } else {
                        t("automatic installation off").to_owned()
                    };
                    i18n::fill(
                        self.tn(
                            "{count} update reported · {automatic}",
                            "{count} updates reported · {automatic}",
                            rows.len(),
                        ),
                        &[
                            ("count", &rows.len().to_string()),
                            ("automatic", &automatic),
                        ],
                    )
                }
                Updates::Failed(message) => {
                    i18n::fill(t("Update check failed: {message}"), &[("message", message)])
                }
            },
            Section::Tasks => {
                let records = match &self.tasks {
                    Tasks::Idle | Tasks::Loading => t("Reading maintenance records…").to_owned(),
                    Tasks::Ready(records) => i18n::fill(
                        self.tn(
                            "{count} recorded decision",
                            "{count} recorded decisions",
                            records.len(),
                        ),
                        &[("count", &records.len().to_string())],
                    ),
                    Tasks::Failed(message) => i18n::fill(
                        t("Task records unavailable: {message}"),
                        &[("message", message)],
                    ),
                };
                let action = match &self.action {
                    Action::None => t("No operation has run in this session.").to_owned(),
                    Action::Confirming { request, .. } => i18n::fill(
                        t("Waiting for confirmation: {id}"),
                        &[("id", request.target.id.as_str())],
                    ),
                    Action::Running { request, .. } => i18n::fill(
                        t("Running {kind} on {id}"),
                        &[
                            ("kind", self.t(request.kind.as_str())),
                            ("id", request.target.id.as_str()),
                        ],
                    ),
                    Action::Finished { outcome } => match outcome {
                        Ok(job) => i18n::fill(
                            t("{kind} {id}: {state}"),
                            &[
                                ("kind", self.t(job.request.kind.as_str())),
                                ("id", job.request.target.id.as_str()),
                                ("state", self.t(job.state.as_str())),
                            ],
                        ),
                        Err(message) => i18n::fill(
                            t("Operation did not run: {message}"),
                            &[("message", message)],
                        ),
                    },
                };
                i18n::fill(
                    t("{records} · {action}"),
                    &[("records", &records), ("action", &action)],
                )
            }
            Section::Settings => match &self.preference_warning {
                Some(_) => {
                    t("Preferences could not be loaded; factory priority is shown.").to_owned()
                }
                None => {
                    t("Source priority applies to new installs and saves automatically.").to_owned()
                }
            },
        };
        i18n::fill(
            t("{source} · {body}"),
            &[("source", &source), ("body", &body)],
        )
    }

    fn render_header(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let section = self.section;
        let status = self.status_line();

        v_flex()
            .w_full()
            .gap_2()
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                SidebarToggleButton::new()
                                    .collapsed(self.collapsed)
                                    .accessibility_label(self.t("Toggle sidebar"))
                                    .on_click(cx.listener(
                                        |this: &mut Shell,
                                         _: &ClickEvent,
                                         _: &mut Window,
                                         cx: &mut Context<Shell>| {
                                            this.collapsed = !this.collapsed;
                                            cx.notify();
                                        },
                                    )),
                            )
                            .child(
                                div()
                                    .text_xl()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(self.t(section.label())),
                            ),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(Input::new(&self.search).cleanable(true).w(px(320.)))
                            .child(
                                Button::new("theme-toggle")
                                    .ghost()
                                    .small()
                                    .icon(Icon::new(if self.dark {
                                        IconName::Sun
                                    } else {
                                        IconName::Moon
                                    }))
                                    .accessibility_label(if self.dark {
                                        self.t("Switch to light theme")
                                    } else {
                                        self.t("Switch to dark theme")
                                    })
                                    .tooltip(if self.dark {
                                        self.t("Switch to light theme")
                                    } else {
                                        self.t("Switch to dark theme")
                                    })
                                    .on_click(cx.listener(
                                        |this: &mut Shell,
                                         _: &ClickEvent,
                                         window: &mut Window,
                                         cx: &mut Context<Shell>| {
                                            this.toggle_theme(window, cx);
                                        },
                                    )),
                            ),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(status),
            )
    }

    fn row_element(
        app: &CatalogApp,
        index: usize,
        advanced: bool,
        language: Language,
        selected: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let package = &app.refs()[0];
        let version = app
            .version()
            .unwrap_or_else(|| i18n::tr(language, "version unknown"));
        let detail = if advanced {
            let origin = if package.provider.as_str() == package.source.as_str() {
                package.source.as_str().to_owned()
            } else {
                i18n::fill(
                    i18n::tr(language, "{source} via {provider}"),
                    &[
                        ("source", package.source.as_str()),
                        ("provider", provider_label(language, package.provider)),
                    ],
                )
            };
            format!("{} · {version} · {origin}", package.id)
        } else {
            format!("{version} · {}", package.source)
        };
        h_flex()
            .w_full()
            .h(px(catalog::ROW_HEIGHT))
            .px(px(24.))
            .gap_3()
            .items_center()
            .cursor_pointer()
            .border_b_1()
            .border_color(theme.border.opacity(0.6))
            .when(selected, |row| row.bg(theme.accent.opacity(0.18)))
            .hover(|style| style.bg(theme.secondary.opacity(0.35)))
            .id(format!("catalog-row-{index}"))
            .on_click(cx.listener(
                move |this: &mut Shell, _: &ClickEvent, _: &mut Window, cx: &mut Context<Shell>| {
                    this.open_details(index, cx);
                },
            ))
            .child(
                Icon::new(IconName::Package)
                    .text_color(theme.muted_foreground)
                    .small(),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .child(app.display_name().to_owned()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(detail),
                    ),
            )
    }

    fn open_collection(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(collection) = self.collections.get(index) else {
            return;
        };
        // A curated entry is a promise about a source-qualified id, not proof
        // that the source is usable here: a hidden row would install nothing.
        let ready = self.ready_providers();
        let (apps, skipped) = curated_selection(collection, &ready);
        if apps.is_empty() {
            return;
        }
        self.curated_skipped = if skipped.is_empty() {
            None
        } else {
            Some(i18n::fill(
                self.tn(
                    " · {count} hidden package: {sources} unavailable",
                    " · {count} hidden packages: {sources} unavailable",
                    collection.packages().len() - apps.len(),
                ),
                &[
                    (
                        "count",
                        &format!("{}", collection.packages().len() - apps.len()),
                    ),
                    ("sources", &skipped.join(", ")),
                ],
            ))
        };
        self.curated = Some(collection.localized_title(self.language).to_owned());
        self.tag = None;
        self.generation += 1;
        self.detail = Detail::Closed;
        self.detail_generation += 1;
        self.list_scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.catalog = Catalog::Ready {
            query: collection.localized_title(self.language).to_owned(),
            apps,
            failures: Vec::new(),
            cached_at: None,
        };
        self.refresh_visible();
        self.selected = None;
        self.item_sizes = catalog::item_sizes(self.visible.len());
        cx.notify();
    }

    fn render_collections(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let mut tags = h_flex().flex_wrap().gap_2();
        for tag in CATEGORY_TAGS {
            tags = tags.child(
                Button::new(format!("category-{tag}"))
                    .small()
                    .label(tag)
                    .on_click(cx.listener(
                        move |this: &mut Shell,
                              _: &ClickEvent,
                              _: &mut Window,
                              cx: &mut Context<Shell>| {
                            this.open_tag(tag, cx);
                        },
                    )),
            );
        }
        let mut content = v_flex().gap_3().p_6().child(
            v_flex()
                .gap_1()
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(self.t("Browse by tag")),
                )
                .child(
                    div()
                        .max_w(px(640.))
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(self.t(
                            "Tags come from each package's own manifest. WinGet publishes them; the other sources do not.",
                        )),
                )
                .child(tags),
        );
        if self.collections.is_empty() {
            return content
                .child(
                    div()
                        .max_w(px(640.))
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(self.t(
                            "Search WinGet community, Microsoft Store and Scoop. Results are read-only observations; nothing is installed.",
                        )),
                )
                .into_any_element();
        }
        content = content
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.t("Curated collections")),
            )
            .child(
                div()
                    .max_w(px(640.))
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(
                        self.t("Editorial selections that reference exact, verified package ids. They are not popularity rankings."),
                    ),
            );
        for (index, collection) in self.collections.iter().enumerate() {
            content = content.child(
                v_flex()
                    .id(format!("collection-{index}"))
                    .gap_1()
                    .p_4()
                    .rounded(px(10.))
                    .border_1()
                    .border_color(theme.border.opacity(0.7))
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.secondary.opacity(0.35)))
                    .on_click(cx.listener(
                        move |this: &mut Shell,
                              _: &ClickEvent,
                              _: &mut Window,
                              cx: &mut Context<Shell>| {
                            this.open_collection(index, cx);
                        },
                    ))
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(collection.localized_title(self.language).to_owned()),
                            )
                            .child(div().text_xs().text_color(theme.muted_foreground).child({
                                let count = collection.packages().len();
                                i18n::fill(
                                    self.tn("{count} package", "{count} packages", count),
                                    &[("count", &count.to_string())],
                                )
                            })),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(collection.localized_description(self.language).to_owned()),
                    )
                    .child(collection_names(self.language, collection, theme)),
            );
        }
        content.into_any_element()
    }

    fn library_filter_buttons(&self, cx: &mut Context<Self>) -> AnyElement {
        let filters = [
            ("library-filter-all", "All", LibraryFilter::All),
            (
                "library-filter-updates",
                "With updates",
                LibraryFilter::Updates,
            ),
            (
                "library-filter-excluded",
                "Excluded",
                LibraryFilter::Excluded,
            ),
        ];
        h_flex()
            .gap_1()
            .children(filters.into_iter().map(|(id, label, filter)| {
                let mut button = Button::new(id).small().label(self.t(label));
                button = if self.library_filter == filter {
                    button.primary()
                } else {
                    button.ghost()
                };
                button.on_click(cx.listener(
                    move |this: &mut Shell,
                          _: &ClickEvent,
                          _: &mut Window,
                          cx: &mut Context<Shell>| {
                        this.library_filter = filter;
                        this.refresh_library_rows();
                        cx.notify();
                    },
                ))
            }))
            .into_any_element()
    }

    /// Rebuilds the installed list's rows after anything they depend on changed.
    ///
    /// The virtual list renders positions, so this index list is the only thing
    /// the frame reads: filtering once here beats filtering every row per frame.
    /// The icon Windows shows for this installation, or the generic package glyph.
    fn app_icon(&self, instance: &InstalledInstance, theme: &Theme) -> AnyElement {
        match self.icons.image(instance.label()) {
            Some(image) => img(ImageSource::Render(image))
                .w(px(20.))
                .h(px(20.))
                .rounded(px(4.))
                .into_any_element(),
            None => Icon::new(IconName::Package)
                .text_color(theme.muted_foreground)
                .small()
                .into_any_element(),
        }
    }

    /// Asks the background executor for the icons of every installed row it has not seen yet.
    ///
    /// The first call also builds the uninstall-key index, so it costs one registry walk; a name
    /// that produced no icon is remembered and never asked for again.
    fn load_icons(&mut self, cx: &mut Context<Self>) {
        let mut names: Vec<String> = Vec::new();
        if let Library::Ready { instances, .. } = &self.library {
            names.extend(instances.iter().map(|instance| instance.label().to_owned()));
        }
        if let Updates::Ready(rows) = &self.updates {
            names.extend(
                rows.iter()
                    .map(|row| row.update.instance.label().to_owned()),
            );
        }
        let pending = self.icons.take_pending(names);
        if pending.is_empty() {
            return;
        }
        let sources = self.icons.sources().cloned();
        let requested = pending.clone();
        let task = cx
            .background_executor()
            .spawn(async move { crate::icon_cache::load(&pending, sources.as_ref()) });
        cx.spawn(async move |this, cx| {
            let batch = task.await;
            let _ = this.update(cx, |shell: &mut Shell, cx| {
                shell.icons.insert(batch, &requested);
                cx.notify();
            });
        })
        .detach();
    }

    fn refresh_library_rows(&mut self) {
        let rows = match &self.library {
            Library::Ready { instances, .. } => library_rows(
                instances,
                self.library_filter,
                &self.updates,
                self.preferences.update_policy(),
                &self.search_text,
            ),
            _ => Vec::new(),
        };
        self.library_rows = Rc::new(rows);
        self.library_row_sizes = catalog::item_sizes(self.library_rows.len());
    }

    fn render_library(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let (instances, failures) = match &self.library {
            Library::Idle | Library::Loading => {
                return empty_pane(theme, self.t("Reading installed software…"));
            }
            Library::Ready {
                instances,
                failures,
                ..
            } => (instances, failures),
        };
        if instances.is_empty() && !failures.is_empty() {
            return empty_pane(
                theme,
                i18n::fill(
                    self.t("Could not read installed software: {message}"),
                    &[("message", &failures[0].message)],
                ),
            );
        }
        if instances.is_empty() {
            return empty_pane(
                theme,
                self.t("WinGet did not report any installations it attributes to its community source."),
            );
        }
        let visible = &self.library_rows;
        let header = h_flex()
            .w_full()
            .px(px(24.))
            .py_2()
            .gap_3()
            .items_center()
            .border_b_1()
            .border_color(theme.border.opacity(0.6))
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!("{} / {}", visible.len(), instances.len())),
            )
            .child(div().flex_1())
            .child(self.library_filter_buttons(cx));
        if visible.is_empty() {
            let message = if self.library_filter == LibraryFilter::Updates
                && !matches!(self.updates, Updates::Ready(_))
            {
                self.t("Checking installed software for updates…")
            } else {
                self.t("No installation matches this filter.")
            };
            return v_flex()
                .size_full()
                .child(header)
                .child(empty_pane(theme, message))
                .into_any_element();
        }
        let row_sizes = self.library_row_sizes.clone();
        let rows = self.library_rows.clone();
        v_flex()
            .size_full()
            .child(header)
            .child(
                div()
                    .id("library-list")
                    .flex_1()
                    .min_h_0()
                    .track_scroll(&self.library_scroll)
                    .child(v_virtual_list(
                        cx.entity(),
                        "library-rows",
                        row_sizes,
                        move |this: &mut Shell,
                              range: Range<usize>,
                              _: &mut Window,
                              cx: &mut Context<Shell>| {
                            let Library::Ready { instances, .. } = &this.library else {
                                return Vec::new();
                            };
                            let theme = cx.theme().clone();
                            range
                                .filter_map(|position| {
                                    let index = *rows.get(position)?;
                                    let instance = instances.get(index)?;
                                    Some(this.library_row(instance, index, &theme, cx))
                                })
                                .collect()
                        },
                    )),
            )
            .into_any_element()
    }

    fn library_row(
        &self,
        instance: &InstalledInstance,
        index: usize,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ownership = match instance.ownership {
            Ownership::Observed { provider } => i18n::fill(
                self.t("observed by {provider}"),
                &[("provider", provider.as_str())],
            ),
            Ownership::Unknown => self.t("ownership unknown").to_owned(),
        };
        let scope = match instance.scope {
            InstallScope::User => self.t("user scope"),
            InstallScope::Machine => self.t("machine scope"),
            InstallScope::Unknown => self.t("scope unknown"),
        };
        h_flex()
            .w_full()
            .h(px(catalog::ROW_HEIGHT))
            .px(px(24.))
            .gap_3()
            .items_center()
            .border_b_1()
            .border_color(theme.border.opacity(0.6))
            .child({
                // The row's own area opens the package, like a Discover row;
                // the buttons beside it keep their own click targets.
                let package = instance.package.clone();
                div()
                    .id(format!("library-row-{index}"))
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap_3()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.secondary.opacity(0.35)))
                    .role(Role::ListItem)
                    .aria_label(format!(
                        "{} {} · {scope} · {ownership}",
                        instance.label(),
                        instance.installed_version
                    ))
                    .on_click(cx.listener(
                        move |this: &mut Shell,
                              _: &ClickEvent,
                              _: &mut Window,
                              cx: &mut Context<Shell>| {
                            this.load_details(package.clone(), cx);
                        },
                    ))
                    .child(self.app_icon(instance, theme))
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(instance.label().to_owned()),
                            )
                            .child(div().text_xs().text_color(theme.muted_foreground).child(
                                format!(
                                    "{} · {} · {scope} · {ownership}",
                                    instance.installed_version, instance.package.source
                                ),
                            )),
                    )
            })
            .child({
                // A source that cannot uninstall must not look like it can.
                let package = instance.package.clone();
                let version = Some(instance.installed_version.clone());
                let scope = instance.scope;
                if uninstall_available(package.provider) {
                    Button::new(format!("uninstall-{index}"))
                        .ghost()
                        .small()
                        .label(self.t("Uninstall…"))
                        .on_click(cx.listener(
                            move |this: &mut Shell,
                                  _: &ClickEvent,
                                  _: &mut Window,
                                  cx: &mut Context<Shell>| {
                                // Removing needs no version: the source removes
                                // what is installed, and Scoop has no pin at all.
                                this.start_operation(
                                    OperationKind::Uninstall,
                                    &package,
                                    None,
                                    scope,
                                    version.clone(),
                                    cx,
                                );
                            },
                        ))
                        .into_any_element()
                } else {
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(self.t("uninstall is not offered for this source"))
                        .into_any_element()
                }
            })
            .child({
                let target = UpdateTarget::of(instance);
                let excluded = self.preferences.update_policy().is_excluded(&target);
                Button::new(format!("exclude-{index}"))
                    .ghost()
                    .small()
                    .label(if excluded {
                        self.t("Include")
                    } else {
                        self.t("Exclude")
                    })
                    .on_click(cx.listener(
                        move |this: &mut Shell,
                              _: &ClickEvent,
                              _: &mut Window,
                              cx: &mut Context<Shell>| {
                            this.toggle_exclusion(target.clone(), cx);
                        },
                    ))
            })
            .into_any_element()
    }

    fn render_updates(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let rows = match &self.updates {
            Updates::Idle | Updates::Loading => {
                return empty_pane(theme, self.t("Checking installed software for updates…"));
            }
            Updates::Failed(message) => {
                return empty_pane(
                    theme,
                    i18n::fill(
                        self.t("Updates are unavailable: {message}"),
                        &[("message", message)],
                    ),
                );
            }
            Updates::Ready(rows) => rows,
        };
        if rows.is_empty() {
            return empty_pane(
                theme,
                self.t("No source reported an update. Automatic installation stays off until you turn it on."),
            );
        }
        let mut list = v_flex().size_full().gap_2().p(px(24.));
        let note = self.pass_note.clone();
        let mut toolbar = h_flex().gap_2().items_center();
        toolbar = toolbar
            .child(
                Button::new("recheck-updates")
                    .ghost()
                    .small()
                    .label(self.t("Check again"))
                    .on_click(cx.listener(
                        |this: &mut Shell,
                         _: &ClickEvent,
                         _: &mut Window,
                         cx: &mut Context<Shell>| {
                            this.load_updates(cx);
                        },
                    )),
            )
            .child(
                Button::new("dry-pass")
                    .ghost()
                    .small()
                    .label(self.t("Dry maintenance pass"))
                    .on_click(cx.listener(
                        |this: &mut Shell,
                         _: &ClickEvent,
                         _: &mut Window,
                         cx: &mut Context<Shell>| {
                            this.run_dry_pass(cx);
                        },
                    )),
            );
        if let Some(note) = note {
            toolbar = toolbar.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(note),
            );
        }
        list = list.child(toolbar);
        if let Some(warning) = &self.updates_warning {
            list = list.child(
                div()
                    .max_w(px(720.))
                    .text_xs()
                    .text_color(theme.warning)
                    .child(warning.clone()),
            );
        }
        for row in rows {
            let update = &row.update;
            // The header already says automatic installation is off, so the
            // rows carry only reasons that are specific to them.
            let decision = match &row.decision {
                Decision::Allowed { .. } => Some(
                    self.t("ready to update automatically once you turn installation on")
                        .to_owned(),
                ),
                Decision::Skipped { reason, .. } if *reason == SkipReason::Disabled => None,
                Decision::Skipped { reason, .. } => Some(self.t(reason.message()).to_owned()),
            };
            list =
                list.child(
                    v_flex()
                        .gap_1()
                        .child({
                            let package = update.instance.package.clone();
                            h_flex()
                            .id(format!("update-row-{}", package.id.as_str()))
                            .gap_3()
                            .items_start()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(|style| style.bg(theme.secondary.opacity(0.35)))
                            .role(Role::ListItem)
                            .aria_label(format!(
                                "{} {} → {}",
                                update.instance.label(),
                                update.instance.installed_version,
                                update.available_version
                            ))
                            .on_click(cx.listener(
                                move |this: &mut Shell,
                                      _: &ClickEvent,
                                      _: &mut Window,
                                      cx: &mut Context<Shell>| {
                                    this.load_details(package.clone(), cx);
                                },
                            ))
                            .child(self.app_icon(&update.instance, theme))
                            .child(
                                v_flex()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(update.instance.label().to_owned()),
                                    )
                                    .child(div().text_xs().text_color(theme.muted_foreground).child(
                                        format!(
                                            "{} → {} · {} · {}",
                                            update.instance.package.id,
                                            update.instance.installed_version,
                                            update.available_version,
                                            update.instance.package.source
                                        ),
                                    ))
                                    .child(if let Some(decision) = decision {
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(decision)
                                            .into_any_element()
                                    } else {
                                        div().into_any_element()
                                    }),
                            )
                        })
                        .child({
                            let package = update.instance.package.clone();
                            let scope = update.instance.scope;
                            let available = update.available_version.clone();
                            let target = UpdateTarget::of(&update.instance);
                            let excluded = self.preferences.update_policy().is_excluded(&target);
                            h_flex()
                            .gap_2()
                            .child(
                                Button::new(format!("update-{}", package.id.as_str()))
                                    .ghost()
                                    .small()
                                    .label(self.t("Update now"))
                                    .on_click(cx.listener(
                                        move |this: &mut Shell,
                                              _: &ClickEvent,
                                              _: &mut Window,
                                              cx: &mut Context<Shell>| {
                                            this.start_operation(
                                                OperationKind::Update,
                                                &package,
                                                Some(available.clone()),
                                                scope,
                                                Some(available.clone()),
                                                cx,
                                            );
                                        },
                                    )),
                            )
                            .child(
                                Button::new(format!("exclude-update-{}", target.id.as_str()))
                                    .ghost()
                                    .small()
                                    .label(if excluded {
                                        self.t("Include")
                                    } else {
                                        self.t("Exclude")
                                    })
                                    .on_click(cx.listener(
                                        move |this: &mut Shell,
                                              _: &ClickEvent,
                                              _: &mut Window,
                                              cx: &mut Context<Shell>| {
                                            this.toggle_exclusion(target.clone(), cx);
                                        },
                                    )),
                            )
                        }),
                );
        }
        list.into_any_element()
    }

    fn render_tasks(&self, theme: &Theme) -> AnyElement {
        let mut content = v_flex().gap_3();
        if let Some(plan) = self.update_plan() {
            let selected = plan.selected.len();
            let skipped = plan
                .candidates
                .iter()
                .filter(|(_, outcome)| matches!(outcome, CandidateOutcome::Skipped(_)))
                .count();
            content = content.child(
                v_flex()
                    .gap_1()
                    .p_3()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(theme.border.opacity(0.7))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .child(self.t("Update-all preview")),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(i18n::fill(
                                self.tn(
                                    "{selected} update eligible, {skipped} skipped by policy.",
                                    "{selected} updates eligible, {skipped} skipped by policy.",
                                    selected,
                                ),
                                &[
                                    ("selected", &selected.to_string()),
                                    ("skipped", &skipped.to_string()),
                                ],
                            )),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(self.t(
                            "This is a preview only; each update still needs its own confirmation.",
                        )),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(self.t(
                            "Arca cannot tell whether an update needs a prompt, so automatic updates wait for manual handling.",
                        )),
                    ),
            );
        }
        match &self.tasks {
            Tasks::Idle | Tasks::Loading => {
                content = content.child(empty_pane(theme, self.t("Reading maintenance records…")));
            }
            Tasks::Failed(message) => {
                content = content.child(empty_pane(
                    theme,
                    i18n::fill(
                        self.t("Task records are unavailable: {message}"),
                        &[("message", message)],
                    ),
                ));
            }
            Tasks::Ready(records) if records.is_empty() => {
                content = content.child(empty_pane(
                    theme,
                    self.t("No maintenance decision has been recorded yet. The updater writes one record per evaluated update."),
                ));
            }
            Tasks::Ready(records) => {
                let mut list = v_flex().id("tasks-list").gap_2().overflow_y_scroll();
                let now = now_unix();
                for record in records {
                    let version = record.version.clone().unwrap_or_else(|| "—".to_owned());
                    // A record about the pass itself has no source or version;
                    // naming the scheduler reads better than "arca · —".
                    let origin = if record.provider == "arca" {
                        self.t("scheduler").to_owned()
                    } else {
                        format!("{} · {version}", record.provider)
                    };
                    let subject = match record.package.as_str() {
                        "Automatic updates" => self.t("Automatic updates").to_owned(),
                        _ => record.package.clone(),
                    };
                    let message = self.task_message(record.message.as_deref().unwrap_or_default());
                    let state = self.task_state(&record.state).to_owned();
                    let age = cache_age(self.language, now, record.at_unix);
                    let state_color = match task_tone(&record.state) {
                        TaskTone::Positive => theme.success,
                        TaskTone::Negative => theme.danger,
                        TaskTone::Busy => theme.warning,
                        TaskTone::Neutral => theme.muted_foreground,
                    };
                    list = list.child(
                        v_flex()
                            .gap_1()
                            .p_3()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(theme.border.opacity(0.7))
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(subject),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(origin),
                                    )
                                    .child(div().flex_1())
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(age),
                                    ),
                            )
                            .child(div().text_xs().text_color(state_color).child(
                                if message.is_empty() {
                                    state
                                } else {
                                    format!("{state} · {message}")
                                },
                            )),
                    );
                }
                content = content.child(list);
            }
        }

        let session = match &self.action {
            Action::None => None,
            Action::Confirming { request, .. } => Some(i18n::fill(
                self.t("Waiting for confirmation: {kind} {id}."),
                &[
                    ("kind", self.t(request.kind.as_str())),
                    ("id", request.target.id.as_str()),
                ],
            )),
            Action::Running { request, .. } => Some(i18n::fill(
                self.t("Running {kind} on {id}. WinGet cannot report reliable progress."),
                &[
                    ("kind", self.t(request.kind.as_str())),
                    ("id", request.target.id.as_str()),
                ],
            )),
            Action::Finished { outcome: Ok(job) } => Some(i18n::fill(
                self.t("{kind} {id}: {state}{message}"),
                &[
                    ("kind", self.t(job.request.kind.as_str())),
                    ("id", job.request.target.id.as_str()),
                    ("state", self.t(job.state.as_str())),
                    (
                        "message",
                        &job.message
                            .as_ref()
                            .map(|message| format!(" · {message}"))
                            .unwrap_or_default(),
                    ),
                ],
            )),
            Action::Finished {
                outcome: Err(error),
            } => Some(i18n::fill(
                self.t("The operation did not run: {error}"),
                &[("error", error)],
            )),
        };
        if let Some(session) = session {
            content = content.child(empty_pane(theme, session));
        }
        content.into_any_element()
    }

    fn render_detail(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let body = match &self.detail {
            Detail::Closed => return div().into_any_element(),
            Detail::ChoiceNeeded { app, reason } => v_flex()
                .gap_3()
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(app.display_name().to_owned()),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(match reason {
                            ChoiceReason::ExplicitUnavailable => {
                                self.t("The requested source is not offered for this app.")
                            }
                            ChoiceReason::OverrideUnavailable => {
                                self.t("This app's preferred source is no longer offered.")
                            }
                            ChoiceReason::NoEligibleSource => {
                                self.t("No offering belongs to a source in your priority list.")
                            }
                        }),
                )
                .child(v_flex().gap_2().children(app.refs().iter().enumerate().map(
                    |(index, package)| {
                        h_flex()
                            .gap_3()
                            .items_center()
                            .child(
                                v_flex()
                                    .flex_1()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_sm()
                                            .child(provider_label(self.language, package.provider)),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(format!("{} · {}", package.source, package.id)),
                                    ),
                            )
                            .child(
                                Button::new(format!("choose-offering-{index}"))
                                    .ghost()
                                    .small()
                                    .label(self.t("Choose"))
                                    .on_click(cx.listener(
                                        move |this: &mut Shell,
                                              _: &ClickEvent,
                                              _: &mut Window,
                                              cx: &mut Context<Shell>| {
                                            this.choose_offering(index, cx);
                                        },
                                    )),
                            )
                    },
                )))
                .into_any_element(),
            Detail::Loading { package } => v_flex()
                .gap_2()
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(package.id.as_str().to_owned()),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(self.t("Loading source details…")),
                )
                .into_any_element(),
            Detail::Failed { message } => v_flex()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.danger)
                        .child(self.t("Details are unavailable.")),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(message.clone()),
                )
                .into_any_element(),
            Detail::Ready {
                details,
                capabilities,
            } => {
                let advanced = self.preferences.advanced();
                let _ = capabilities;
                let mut content = v_flex()
                    .gap_3()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(details.name.clone()),
                    )
                    .child(meta_line(
                        theme,
                        self.t("Source"),
                        details.package.source.to_string(),
                    ))
                    .child(meta_line(
                        theme,
                        self.t("Package id"),
                        details.package.id.as_str().to_owned(),
                    ))
                    .child(meta_line(
                        theme,
                        self.t("Version"),
                        details
                            .version
                            .clone()
                            .unwrap_or_else(|| self.t("not reported by the source").to_owned()),
                    ));

                if advanced {
                    content = content.child(meta_line(
                        theme,
                        self.t("Provider"),
                        provider_label(self.language, details.package.provider).to_owned(),
                    ));
                }
                if let Some(publisher) = &details.publisher {
                    content =
                        content.child(meta_line(theme, self.t("Publisher"), publisher.clone()));
                }
                if let Some(license) = &details.license {
                    content = content.child(meta_line(theme, self.t("License"), license.clone()));
                }
                if let Some(pricing) = &details.pricing {
                    content = content.child(meta_line(theme, self.t("Pricing"), pricing.clone()));
                }
                if let Some(category) = &details.category {
                    content = content.child(meta_line(theme, self.t("Category"), category.clone()));
                }
                if let Some(sha256) = details.installer_sha256.as_ref().filter(|_| advanced) {
                    content =
                        content.child(meta_line(theme, self.t("Installer SHA256"), sha256.clone()));
                }
                if let Some(homepage) = details.homepage.clone() {
                    let openable = is_openable_url(&homepage);
                    let url_to_open = homepage.clone();
                    let mut row = h_flex().gap_2().items_center().child(meta_line(
                        theme,
                        self.t("Homepage"),
                        homepage.clone(),
                    ));
                    if openable {
                        row = row.child(
                            Button::new("open-homepage")
                                .ghost()
                                .small()
                                .label(self.t("Open homepage"))
                                .on_click(cx.listener(
                                    move |_: &mut Shell,
                                          _: &ClickEvent,
                                          _: &mut Window,
                                          cx: &mut Context<Shell>| {
                                        cx.open_url(&url_to_open);
                                    },
                                )),
                        );
                    }
                    content = content.child(row);
                }
                if details.package.provider == ProviderKind::MsStore
                    && let Some(product_id) = details.store_product_id.as_deref()
                    && let Some(url) = store_page_url(product_id)
                {
                    content = content.child(
                                h_flex().gap_2().items_center().child(
                                    Button::new("open-store-page")
                                        .ghost()
                                        .small()
                                        .label(self.t("Open in Microsoft Store"))
                                        .on_click(cx.listener(
                                            move |_: &mut Shell,
                                                  _: &ClickEvent,
                                                  _: &mut Window,
                                                  cx: &mut Context<Shell>| {
                                                cx.open_url(&url);
                                            },
                                        )),
                                ),
                            );
                }
                // The Store's terms are shown before consent, from the URL the
                // source reports; no terms link is invented when it reports none.
                if details.package.provider == ProviderKind::MsStore
                    && let Some(terms) = details.terms_url.clone()
                    && is_openable_url(&terms)
                {
                    content = content.child(
                        h_flex().gap_2().items_center().child(
                            Button::new("open-store-terms")
                                .ghost()
                                .small()
                                .label(self.t("Store terms"))
                                .on_click(cx.listener(
                                    move |_: &mut Shell,
                                          _: &ClickEvent,
                                          _: &mut Window,
                                          cx: &mut Context<Shell>| {
                                        cx.open_url(&terms);
                                    },
                                )),
                        ),
                    );
                }
                if let Some(description) = &details.description {
                    content =
                        content.child(meta_line(theme, self.t("Description"), description.clone()));
                }

                let key = self.override_key(&details.package);
                let preferred = self.preferences.per_app_override(&key).cloned();
                let package = details.package.clone();
                let prefer_package = package.clone();
                content = content.child(meta_line(
                    theme,
                    self.t("Preferred source"),
                    preferred
                        .as_ref()
                        .map(|choice| choice.source().as_str().to_owned())
                        .unwrap_or_else(|| self.t("follows the global priority").to_owned()),
                ));
                let mut preference_row = h_flex().gap_2().child(
                    Button::new("prefer-source")
                        .ghost()
                        .small()
                        .label(self.t("Always use this source"))
                        .on_click(cx.listener(
                            move |this: &mut Shell,
                                  _: &ClickEvent,
                                  _: &mut Window,
                                  cx: &mut Context<Shell>| {
                                this.prefer_source(&prefer_package, cx);
                            },
                        )),
                );
                if preferred.is_some() {
                    preference_row = preference_row.child(
                        Button::new("clear-source-preference")
                            .ghost()
                            .small()
                            .label(self.t("Clear"))
                            .on_click(cx.listener(
                                move |this: &mut Shell,
                                      _: &ClickEvent,
                                      _: &mut Window,
                                      cx: &mut Context<Shell>| {
                                    this.clear_source_preference(&package, cx);
                                },
                            )),
                    );
                }
                content.child(preference_row).into_any_element()
            }
        };

        // The action stays pinned below the scrolling metadata: a long
        // description must never push "Install" or "Update" out of sight.
        let action = match &self.detail {
            Detail::Ready {
                details,
                capabilities,
            } => Some(self.render_detail_action(
                theme,
                Some(capabilities),
                Some(details.as_ref()),
                cx,
            )),
            _ => None,
        };

        v_flex()
            .id("detail-panel")
            .w(px(380.))
            .h_full()
            .flex_shrink_0()
            .gap_3()
            .p(px(20.))
            .border_l_1()
            .border_color(theme.border.opacity(0.7))
            .bg(theme.sidebar.opacity(0.45))
            .child(
                h_flex().w_full().justify_end().child(
                    Button::new("close-detail")
                        .ghost()
                        .small()
                        .label(self.t("Close"))
                        .on_click(cx.listener(
                            |this: &mut Shell,
                             _: &ClickEvent,
                             _: &mut Window,
                             cx: &mut Context<Shell>| {
                                this.close_details(cx);
                            },
                        )),
                ),
            )
            .child(
                div()
                    .id("detail-body")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .child(body),
            )
            .when_some(action, |panel, action| panel.child(action))
            .into_any_element()
    }

    /// The removal control for an installation the source can remove.
    fn uninstall_button(
        &self,
        package: &PackageRef,
        installed: &InstalledInstance,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !uninstall_available(package.provider) {
            return div().into_any_element();
        }
        let package = package.clone();
        let scope = installed.scope;
        Button::new("detail-uninstall")
            .ghost()
            .label(self.t("Uninstall…"))
            .on_click(cx.listener(
                move |this: &mut Shell, _: &ClickEvent, _: &mut Window, cx: &mut Context<Shell>| {
                    // Removing needs no version: the source removes what is
                    // installed, and Scoop has no pin at all.
                    this.start_operation(OperationKind::Uninstall, &package, None, scope, None, cx);
                },
            ))
            .into_any_element()
    }

    /// Consent and job state for the selected offering.
    ///
    /// A mutation is only reachable through an explicit confirmation of the
    /// exact source-qualified identity shown above it.
    fn render_detail_action(
        &self,
        theme: &Theme,
        capabilities: Option<&ProviderCapabilities>,
        details: Option<&CatalogDetails>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match &self.action {
            Action::None => {
                let (Some(capabilities), Some(details)) = (capabilities, details) else {
                    return div().into_any_element();
                };
                if matches!(self.library, Library::Loading) {
                    return div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(self.t("Checking the installed state…"))
                        .into_any_element();
                }
                let installed = self.installed_for(&details.package);
                match detail_offer(
                    installed
                        .as_ref()
                        .map(|instance| instance.installed_version.as_str()),
                    details.version.as_deref(),
                    capabilities,
                ) {
                    DetailOffer::Update => {
                        let Some(installed) = installed.as_ref() else {
                            return div().into_any_element();
                        };
                        v_flex()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(i18n::fill(
                                        self.t("Installed {version}."),
                                        &[("version", installed.installed_version.as_str())],
                                    )),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(
                                        Button::new("start-update")
                                            .primary()
                                            .label(self.t("Update…"))
                                            .on_click(cx.listener(
                                                |this: &mut Shell,
                                                 _: &ClickEvent,
                                                 _: &mut Window,
                                                 cx: &mut Context<Shell>| {
                                                    this.start_update(cx);
                                                },
                                            )),
                                    )
                                    .child(self.uninstall_button(&details.package, installed, cx)),
                            )
                            // The pane already names the source and the package;
                            // repeating them as "winget" was wrong for non-WinGet
                            // offerings and stale for anything but winget.
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(self.t("The exact command and its agreement flags appear before anything runs.")),
                            )
                            .into_any_element()
                    }
                    DetailOffer::UpToDate => {
                        let Some(installed) = installed.as_ref() else {
                            return div().into_any_element();
                        };
                        v_flex()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(i18n::fill(
                                        self.t("Installed {version}. The source lists this version as the newest one."),
                                        &[("version", installed.installed_version.as_str())],
                                    )),
                            )
                            .child(self.uninstall_button(&details.package, installed, cx))
                            .into_any_element()
                    }
                    DetailOffer::ReadOnlyInstalled => {
                        let Some(installed) = installed.as_ref() else {
                            return div().into_any_element();
                        };
                        v_flex()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(i18n::fill(
                                        self.t("Installed {version}. This source is read-only in this build, so no update is offered."),
                                        &[("version", installed.installed_version.as_str())],
                                    )),
                            )
                            .child(self.uninstall_button(&details.package, installed, cx))
                            .into_any_element()
                    }
                    DetailOffer::Install => v_flex()
                        .gap_2()
                        .child(
                            Button::new("start-install")
                                .primary()
                                .label(self.t("Install…"))
                                .on_click(cx.listener(
                                    |this: &mut Shell,
                                     _: &ClickEvent,
                                     _: &mut Window,
                                     cx: &mut Context<Shell>| {
                                        this.start_install(cx);
                                    },
                                )),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(self.t("The exact command and its agreement flags appear before anything runs.")),
                        )
                        .into_any_element(),
                    DetailOffer::ReadOnly => div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(self.t("This source is read-only in this build; no install action is offered."))
                        .into_any_element(),
                }
            }
            // The consent and result card is rendered by the shell-wide bar so a
            // scrolled detail pane cannot clip its buttons.
            Action::Confirming { .. } | Action::Running { .. } | Action::Finished { .. } => {
                div().into_any_element()
            }
        }
    }

    /// The consent, running and result card.
    ///
    /// It is docked at the bottom of the window rather than inside the detail
    /// pane: a long description or a 175% scale used to push the buttons past
    /// the window edge, where they could not be clicked at all.
    fn render_action_card(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        match &self.action {
            Action::Confirming {
                request,
                offered_version,
            } => v_flex()
                .gap_2()
                .p(px(12.))
                .rounded(px(8.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.secondary.opacity(0.4))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .child(i18n::fill(
                            self.t(match request.kind {
                                OperationKind::Install => "Install {id}?",
                                OperationKind::Update => "Update {id}?",
                                OperationKind::Uninstall => "Uninstall {id}?",
                            }),
                            &[("id", request.target.id.as_str())],
                        )),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(i18n::fill(
                            self.t("Source {source} · {offer}"),
                            &[
                                (
                                    "source",
                                    &format!(
                                        "{} · {}",
                                        provider_label(self.language, request.target.provider),
                                        request.target.source.as_str()
                                    ),
                                ),
                                (
                                    "offer",
                                    // Removing takes no version: the source
                                    // removes what it observed, so the card
                                    // names that instead of an offer.
                                    &match (request.kind, offered_version.as_deref()) {
                                        (OperationKind::Uninstall, Some(version)) => i18n::fill(
                                            self.t("installed {version}"),
                                            &[("version", version)],
                                        ),
                                        (OperationKind::Uninstall, None) => {
                                            self.t("installed version not reported").to_owned()
                                        }
                                        (_, Some(version)) => i18n::fill(
                                            self.t("offers {version}"),
                                            &[("version", version)],
                                        ),
                                        (_, None) => self.t("version not reported").to_owned(),
                                    },
                                ),
                            ],
                        )),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(match arca_providers::preview_command(request) {
                            Ok(command) => format!("$ {command}"),
                            Err(_) => self
                                .t("The exact command could not be built for this request.")
                                .to_owned(),
                        }),
                )
                .when(
                    request.version.is_none()
                        && offered_version.is_some()
                        && !arca_providers::declared_capabilities(request.target.provider)
                            .version_pinning,
                    |body| {
                        body.child(
                            div().text_xs().text_color(theme.muted_foreground).child(
                                self.t("This manager installs whatever its source lists when the command runs; the version above is what it lists now."),
                            ),
                        )
                    },
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(match request.kind {
                            OperationKind::Uninstall => self
                                .t("Arca will remove this exact package from the device. The manager's own checks still apply."),
                            _ => self
                                .t("Arca runs this command itself. This changes software on this device; the source's own checks still apply."),
                        }),
                )
                .when(request.target.provider == ProviderKind::MsStore, |body| {
                    body.child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(self.t(
                                "The Store decides the version. Entitlement, account and region rules still apply, and Arca does not work around them.",
                            )),
                    )
                })
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("confirm-install")
                                .primary()
                                .small()
                                .label(self.t(match request.kind {
                                    OperationKind::Install => "Confirm install",
                                    OperationKind::Update => "Confirm update",
                                    OperationKind::Uninstall => "Confirm uninstall",
                                }))
                                .on_click(cx.listener(
                                    |this: &mut Shell,
                                     _: &ClickEvent,
                                     _: &mut Window,
                                     cx: &mut Context<Shell>| {
                                        this.confirm_action(cx);
                                    },
                                )),
                        )
                        .child(
                            Button::new("cancel-install")
                                .ghost()
                                .small()
                                .label(self.t("Cancel"))
                                .on_click(cx.listener(
                                    |this: &mut Shell,
                                     _: &ClickEvent,
                                     _: &mut Window,
                                     cx: &mut Context<Shell>| {
                                        this.cancel_action(cx);
                                    },
                                )),
                        ),
                )
                .into_any_element(),
            Action::Running { request, .. } => v_flex()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .child(i18n::fill(
                            self.t("Running {kind} on {id}."),
                            &[
                                ("kind", self.t(request.kind.as_str())),
                                ("id", request.target.id.as_str()),
                            ],
                        )),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(self.t("WinGet does not report reliable progress here; the result is reconciled against installed state when it finishes.")),
                )
                .into_any_element(),
            Action::Finished { outcome } => {
                let (title, message) = match outcome {
                    Ok(job) => (
                        self.t(match job.state {
                            arca_core::JobState::Succeeded => "Operation succeeded",
                            arca_core::JobState::Failed => "Operation failed",
                            arca_core::JobState::Canceled => "Operation canceled",
                            arca_core::JobState::Unverified => "Operation unverified",
                            _ => "Operation finished",
                        })
                        .to_owned(),
                        job.message.clone().unwrap_or_default(),
                    ),
                    Err(error) => (self.t("Operation did not run").to_owned(), error.clone()),
                };
                v_flex()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(message),
                    )
                    .child(
                        Button::new("dismiss-action")
                            .ghost()
                            .small()
                            .label(self.t("Done"))
                            .on_click(cx.listener(
                                |this: &mut Shell,
                                 _: &ClickEvent,
                                 _: &mut Window,
                                 cx: &mut Context<Shell>| {
                                    this.dismiss_action(cx);
                                },
                            )),
                    )
                    .into_any_element()
            },
            _ => div().into_any_element(),
        }
    }

    /// The consent and job card shown outside the detail pane.
    ///
    /// Library and Updates start operations without opening a detail pane, so
    /// the exact request must still be visible and cancellable there.
    fn render_operation_bar(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        if matches!(self.action, Action::None) {
            return div().into_any_element();
        }
        div()
            .w_full()
            .child(
                div()
                    .p(px(12.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.background)
                    .child(self.render_action_card(theme, cx)),
            )
            .into_any_element()
    }

    fn render_list(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        match self.section {
            Section::Library => return self.render_library(theme, cx),
            Section::Updates => return self.render_updates(theme, cx),
            Section::Tasks => return self.render_tasks(theme),
            Section::Settings => {
                let priority = self.preferences.source_priority().to_vec();
                let mut panel = v_flex()
                    .id("settings-panel")
                    .size_full()
                    .overflow_y_scroll()
                    .p(px(32.))
                    .gap_4()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.t("Install source priority")),
                    )
                    .child(
                        div()
                            .max_w(px(640.))
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(
                                self.t("Arca installs from the first eligible source below. Updates and uninstalls always use the source that owns the installation."),
                            ),
                    );
                let priority_len = priority.len();
                for (index, source) in priority.iter().enumerate() {
                    panel =
                        panel.child(
                            h_flex()
                                .w_full()
                                .max_w(px(640.))
                                .gap_3()
                                .items_center()
                                .child(
                                    div()
                                        .w(px(24.))
                                        .text_sm()
                                        .text_color(theme.muted_foreground)
                                        .child(format!("{}", index + 1)),
                                )
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .gap_1()
                                        .child(div().text_sm().child(provider_label(
                                            self.language,
                                            source.provider(),
                                        )))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme.muted_foreground)
                                                .child(source.source().to_string()),
                                        ),
                                )
                                // The first row has nowhere to go up and the last
                                // nowhere to go down, so those buttons are not drawn.
                                .child(if index == 0 {
                                    div().w(px(56.)).into_any_element()
                                } else {
                                    Button::new(format!("priority-up-{index}"))
                                    .ghost()
                                    .small()
                                    .label(self.t("Up"))
                                    .on_click(cx.listener(
                                        move |this: &mut Shell,
                                              _: &ClickEvent,
                                              _: &mut Window,
                                              cx: &mut Context<Shell>| {
                                            this.move_source_priority(index, -1, cx);
                                        },
                                    ))
                                    .into_any_element()
                                })
                                .child(if index + 1 == priority_len {
                                    div().w(px(56.)).into_any_element()
                                } else {
                                    Button::new(format!("priority-down-{index}"))
                                    .ghost()
                                    .small()
                                    .label(self.t("Down"))
                                    .on_click(cx.listener(
                                        move |this: &mut Shell,
                                              _: &ClickEvent,
                                              _: &mut Window,
                                              cx: &mut Context<Shell>| {
                                            this.move_source_priority(index, 1, cx);
                                        },
                                    ))
                                    .into_any_element()
                                }),
                        );
                }
                let policy = self.preferences.update_policy();
                let window = policy.window();
                panel = panel.child(
                    div()
                        .pt_4()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(self.t("Automatic updates")),
                );
                panel = panel.child(
                    div()
                        .max_w(px(640.))
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(
                            self.t("Automatic installation is off until you turn it on. Arca only updates software whose owning manager it has observed, inside the maintenance window, and skips anything that needs a prompt, new terms or a running app."),
                        ),
                );
                panel = panel.child(
                    h_flex()
                        .gap_3()
                        .items_center()
                        .child(
                            Button::new("toggle-automatic-updates")
                                .small()
                                .label(if policy.automatic_install() {
                                    self.t("Automatic installation: On")
                                } else {
                                    self.t("Automatic installation: Off")
                                })
                                .on_click(cx.listener(
                                    |this: &mut Shell,
                                     _: &ClickEvent,
                                     _: &mut Window,
                                     cx: &mut Context<Shell>| {
                                        this.toggle_automatic_updates(cx);
                                    },
                                )),
                        )
                        .child(
                            Button::new("window-earlier")
                                .ghost()
                                .small()
                                .label(self.t("Earlier"))
                                .on_click(cx.listener(
                                    |this: &mut Shell,
                                     _: &ClickEvent,
                                     _: &mut Window,
                                     cx: &mut Context<Shell>| {
                                        this.shift_window(-1, cx);
                                    },
                                )),
                        )
                        .child(
                            Button::new("window-later")
                                .ghost()
                                .small()
                                .label(self.t("Later"))
                                .on_click(cx.listener(
                                    |this: &mut Shell,
                                     _: &ClickEvent,
                                     _: &mut Window,
                                     cx: &mut Context<Shell>| {
                                        this.shift_window(1, cx);
                                    },
                                )),
                        )
                        .child(div().text_xs().text_color(theme.muted_foreground).child({
                            let excluded = policy.exclusions().count();
                            let start = format!(
                                "{:02}:{:02}",
                                window.start_minute() / 60,
                                window.start_minute() % 60
                            );
                            let end = format!(
                                "{:02}:{:02}",
                                window.end_minute() / 60,
                                window.end_minute() % 60
                            );
                            if excluded == 0 {
                                i18n::fill(
                                    self.t("Window {start}–{end} · nothing excluded"),
                                    &[("start", &start), ("end", &end)],
                                )
                            } else {
                                i18n::fill(
                                    self.tn(
                                        "Window {start}–{end} · {count} excluded package",
                                        "Window {start}–{end} · {count} excluded packages",
                                        excluded,
                                    ),
                                    &[
                                        ("start", &start),
                                        ("end", &end),
                                        ("count", &excluded.to_string()),
                                    ],
                                )
                            }
                        })),
                );
                panel = panel.child(
                    div()
                        .pt_4()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(self.t("Package managers")),
                );
                panel = panel.child(
                    div()
                        .max_w(px(640.))
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(
                            self.t("Arca uses the managers already on this device and never installs or repairs one on its own. When a manager is missing, its official steps appear here for you to run."),
                        ),
                );
                let statuses: Vec<(String, String, Vec<String>, Option<String>)> =
                    match &self.health {
                        Health::Probing => {
                            vec![(
                                self.t("Checking…").to_owned(),
                                String::new(),
                                Vec::new(),
                                None,
                            )]
                        }
                        Health::Known(statuses) => statuses
                            .iter()
                            .map(|status| {
                                let (state, setup, page) = match &status.health {
                                    ProviderHealth::Ready {
                                        version: Some(version),
                                    } => (
                                        i18n::fill(
                                            self.t("Ready · {version}"),
                                            &[("version", version)],
                                        ),
                                        Vec::new(),
                                        None,
                                    ),
                                    ProviderHealth::Ready { version: None } => (
                                        self.t("Ready · version not reported").to_owned(),
                                        Vec::new(),
                                        None,
                                    ),
                                    ProviderHealth::Missing { guidance } => (
                                        self.t("Missing").to_owned(),
                                        setup_lines(self.language, status.label, guidance),
                                        setup_page(status.label),
                                    ),
                                    ProviderHealth::Broken { reason } => (
                                        self.t("Broken").to_owned(),
                                        setup_lines(self.language, status.label, reason),
                                        setup_page(status.label),
                                    ),
                                };
                                (status.label.to_owned(), state, setup, page)
                            })
                            .collect(),
                    };
                for (label, state, setup, page) in statuses {
                    let mut row = v_flex().max_w(px(640.)).gap_1().child(
                        h_flex().gap_3().child(div().text_sm().child(label)).child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(state),
                        ),
                    );
                    if !setup.is_empty() {
                        let mut block = v_flex().max_w(px(640.)).gap_1();
                        for line in setup {
                            block = block.child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(line),
                            );
                        }
                        row = row.child(block);
                    }
                    if let Some(page) = page {
                        let label = self.t("Open the official page").to_owned();
                        row = row.child(
                            Button::new("open-setup-page")
                                .ghost()
                                .small()
                                .label(label)
                                .on_click(move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                                    cx.open_url(&page);
                                }),
                        );
                    }
                    panel = panel.child(row);
                }
                panel = panel.child(
                    Button::new("reprobe-sources")
                        .ghost()
                        .small()
                        .label(self.t("Check again"))
                        .on_click(cx.listener(
                            |this: &mut Shell,
                             _: &ClickEvent,
                             _: &mut Window,
                             cx: &mut Context<Shell>| {
                                this.health = Health::Probing;
                                this.probe_source(cx);
                                cx.notify();
                            },
                        )),
                );
                panel = panel.child(
                    div()
                        .pt_4()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(self.t("Interface")),
                );
                panel = panel.child(
                    h_flex()
                        .max_w(px(640.))
                        .gap_3()
                        .items_center()
                        .child(div().text_sm().child(
                            self.t(
                                "Advanced mode — show package ids, providers and exact identity",
                            ),
                        ))
                        .child(
                            Button::new("mode-simple")
                                .small()
                                .when(!self.preferences.advanced(), |button| button.primary())
                                .when(self.preferences.advanced(), |button| button.ghost())
                                .label(self.t("Simple"))
                                .on_click(cx.listener(
                                    |this: &mut Shell,
                                     _: &ClickEvent,
                                     _: &mut Window,
                                     cx: &mut Context<Shell>| {
                                        this.set_advanced_mode(false, cx);
                                    },
                                )),
                        )
                        .child(
                            Button::new("mode-advanced")
                                .small()
                                .when(self.preferences.advanced(), |button| button.primary())
                                .when(!self.preferences.advanced(), |button| button.ghost())
                                .label(self.t("Advanced"))
                                .on_click(cx.listener(
                                    |this: &mut Shell,
                                     _: &ClickEvent,
                                     _: &mut Window,
                                     cx: &mut Context<Shell>| {
                                        this.set_advanced_mode(true, cx);
                                    },
                                )),
                        ),
                );
                panel = panel.child(
                    div()
                        .pt_4()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(self.t("When the window closes")),
                );
                panel = panel.child(
                    h_flex()
                        .max_w(px(640.))
                        .gap_3()
                        .items_center()
                        .child(div().text_sm().child(
                            self.t("Tray mode keeps Arca available after the window is closed."),
                        ))
                        .child(
                            Button::new("window-foreground")
                                .small()
                                .when(
                                    self.closed_window == ClosedWindowMode::Foreground,
                                    |button| button.primary(),
                                )
                                .when(
                                    self.closed_window != ClosedWindowMode::Foreground,
                                    |button| button.ghost(),
                                )
                                .label(self.t("Foreground"))
                                .on_click(cx.listener(
                                    |this: &mut Shell,
                                     _: &ClickEvent,
                                     _: &mut Window,
                                     cx: &mut Context<Shell>| {
                                        this.set_closed_window(ClosedWindowMode::Foreground, cx);
                                    },
                                )),
                        )
                        .child(
                            Button::new("window-tray")
                                .small()
                                .when(self.closed_window == ClosedWindowMode::Tray, |button| {
                                    button.primary()
                                })
                                .when(self.closed_window != ClosedWindowMode::Tray, |button| {
                                    button.ghost()
                                })
                                .label(self.t("Tray"))
                                .on_click(cx.listener(
                                    |this: &mut Shell,
                                     _: &ClickEvent,
                                     _: &mut Window,
                                     cx: &mut Context<Shell>| {
                                        this.set_closed_window(ClosedWindowMode::Tray, cx);
                                    },
                                )),
                        ),
                );
                panel = panel.child(
                    h_flex()
                        .max_w(px(640.))
                        .gap_3()
                        .items_center()
                        .child(div().text_sm().child(
                            self.t("Scheduled mode runs the same checks without an open window."),
                        ))
                        .child(
                            Button::new("window-scheduler")
                                .small()
                                .when(
                                    self.closed_window == ClosedWindowMode::Scheduler,
                                    |button| button.primary(),
                                )
                                .when(
                                    self.closed_window != ClosedWindowMode::Scheduler,
                                    |button| button.ghost(),
                                )
                                .label(self.t("Scheduled"))
                                .on_click(cx.listener(
                                    |this: &mut Shell,
                                     _: &ClickEvent,
                                     _: &mut Window,
                                     cx: &mut Context<Shell>| {
                                        this.set_closed_window(ClosedWindowMode::Scheduler, cx);
                                    },
                                )),
                        ),
                );
                panel = panel.child(self.scheduler_controls(cx));
                panel = panel.child(
                    div().pt_1().text_xs().text_color(theme.muted_foreground).child(
                        self.t(
                            "Registering changes this Windows account's scheduled tasks. Arca creates only its own task, runs it as the current user, and never elevates it.",
                        ),
                    ),
                );
                panel = panel.child(
                    h_flex()
                        .max_w(px(640.))
                        .gap_3()
                        .items_center()
                        .child(div().text_sm().child(self.t("Language")))
                        .child(
                            Button::new("language-en")
                                .ghost()
                                .small()
                                .label("English")
                                .on_click(cx.listener(
                                    |this: &mut Shell,
                                     _: &ClickEvent,
                                     _: &mut Window,
                                     cx: &mut Context<Shell>| {
                                        this.set_language(Language::En, cx);
                                    },
                                )),
                        )
                        .child(
                            Button::new("language-zh-cn")
                                .ghost()
                                .small()
                                .label("简体中文")
                                .on_click(cx.listener(
                                    |this: &mut Shell,
                                     _: &ClickEvent,
                                     _: &mut Window,
                                     cx: &mut Context<Shell>| {
                                        this.set_language(Language::ZhCn, cx);
                                    },
                                )),
                        ),
                );
                panel = panel.child(
                    div()
                        .pt_4()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(self.t("Offline data")),
                );
                panel = panel.child(
                    h_flex()
                        .max_w(px(640.))
                        .gap_3()
                        .items_center()
                        .child(div().text_sm().child(i18n::fill(
                            self.tn(
                                "{count} cached search · inventory {state}",
                                "{count} cached searches · inventory {state}",
                                self.cache.search_count(),
                            ),
                            &[
                                ("count", &self.cache.search_count().to_string()),
                                (
                                    "state",
                                    if self.cache.cached_inventory().is_some() {
                                        self.t("cached")
                                    } else {
                                        self.t("not cached")
                                    },
                                ),
                            ],
                        )))
                        .child(
                            Button::new("clear-cache")
                                .ghost()
                                .small()
                                .label(self.t("Clear cache"))
                                .on_click(cx.listener(
                                    |this: &mut Shell,
                                     _: &ClickEvent,
                                     _: &mut Window,
                                     cx: &mut Context<Shell>| {
                                        this.clear_cache(cx);
                                    },
                                )),
                        ),
                );
                panel = panel.child(
                    div()
                        .pt_4()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(self.t("Identity mappings")),
                );
                panel = panel.child(
                    div()
                        .max_w(px(640.))
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(i18n::fill(
                            self.t("Mappings group exact package IDs from different sources under one app. Display names never group packages. Local groups in {path} take precedence over the bundled ones and are validated on load."),
                            &[(
                                "path",
                                &self
                                    .mapping_store
                                    .as_ref()
                                    .map(|store| store.path().display().to_string())
                                    .unwrap_or_else(|| "mappings.json".into()),
                            )],
                        )),
                );
                for group in &self.bundled_mappings {
                    panel = panel.child(mapping_group_row(theme, group, self.t("bundled")));
                }
                if self.local_mappings.is_empty() {
                    panel = panel.child(
                        div()
                            .max_w(px(640.))
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(self.t("No local mappings.")),
                    );
                } else {
                    for group in &self.local_mappings {
                        panel = panel.child(mapping_group_row(theme, group, self.t("local")));
                    }
                    panel = panel.child(
                        div().max_w(px(640.)).child(
                            Button::new("reset-local-mappings")
                                .ghost()
                                .small()
                                .label(self.t("Reset local mappings"))
                                .on_click(cx.listener(
                                    |this: &mut Shell,
                                     _: &ClickEvent,
                                     _: &mut Window,
                                     cx: &mut Context<Shell>| {
                                        this.reset_local_mappings(cx);
                                    },
                                )),
                        ),
                    );
                }
                if let Some(warning) = &self.mapping_warning {
                    panel = panel.child(
                        div()
                            .max_w(px(640.))
                            .text_xs()
                            .text_color(theme.warning)
                            .child(i18n::fill(
                                self.t("Identity mappings were not fully applied: {warning}"),
                                &[("warning", warning)],
                            )),
                    );
                }
                if let Some(note) = &self.settings_note {
                    panel = panel.child(
                        div()
                            .max_w(px(640.))
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(note.clone()),
                    );
                }
                panel = panel.child(
                    div()
                        .pt_4()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(self.t("Diagnostics")),
                );
                panel = panel.child(
                    div()
                        .max_w(px(640.))
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(self.t("The copied report lists source health, jobs, counts and warnings. User-profile paths are redacted; it never includes command lines or tokens.")),
                );
                panel = panel.child(
                    Button::new("copy-diagnostics")
                        .small()
                        .label(self.t("Copy diagnostics"))
                        .on_click(cx.listener(
                            |this: &mut Shell,
                             _: &ClickEvent,
                             _: &mut Window,
                             cx: &mut Context<Shell>| {
                                this.copy_diagnostics(cx);
                            },
                        )),
                );
                panel = panel.child(
                    div()
                        .max_w(px(640.))
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(i18n::fill(
                            self.t("Saved to {}. Source priority and the automatic-update policy save immediately."),
                            &[(
                                "path",
                                &self
                                    .preference_store
                                    .as_ref()
                                    .map(|store| store.path().display().to_string())
                                    .unwrap_or_else(|| {
                                        self.t("no user profile (changes last one session)")
                                            .to_owned()
                                    }),
                            )],
                        )),
                );
                if let Some(warning) = &self.preference_warning {
                    panel = panel.child(
                        div()
                            .max_w(px(640.))
                            .text_xs()
                            .text_color(theme.warning)
                            .child(i18n::fill(
                                self.t("Preferences were not loaded: {warning}"),
                                &[("warning", warning)],
                            )),
                    );
                }
                if let Some(warning) = &self.cache_warning {
                    panel = panel.child(
                        div()
                            .max_w(px(640.))
                            .text_xs()
                            .text_color(theme.warning)
                            .child(i18n::fill(
                                self.t("Offline results are unavailable: {warning}"),
                                &[("warning", warning)],
                            )),
                    );
                }
                return panel.into_any_element();
            }
            Section::Discover => {}
        }

        match &self.catalog {
            Catalog::Ready { apps, .. } if !apps.is_empty() => {
                let header = h_flex()
                    .w_full()
                    .px(px(24.))
                    .py_2()
                    .gap_3()
                    .items_center()
                    .border_b_1()
                    .border_color(theme.border.opacity(0.6))
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!("{} / {}", self.visible.len(), apps.len())),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground.opacity(0.8))
                            .child(self.t("↑↓ select · Enter open · Esc close")),
                    )
                    .child(div().flex_1())
                    .child(self.source_filter_buttons(cx));
                if self.visible.is_empty() {
                    return v_flex()
                        .size_full()
                        .child(header)
                        .child(empty_pane(
                            theme,
                            self.t("No result comes from this source."),
                        ))
                        .into_any_element();
                }
                let item_sizes = self.item_sizes.clone();
                v_flex()
                    .size_full()
                    .id("catalog-panel")
                    .focusable()
                    .tab_stop(true)
                    .track_focus(&self.list_focus)
                    .on_key_down(cx.listener(
                        |this: &mut Shell,
                         event: &KeyDownEvent,
                         _: &mut Window,
                         cx: &mut Context<Shell>| {
                            match event.keystroke.key.as_str() {
                                "down" => this.move_selection(1, cx),
                                "up" => this.move_selection(-1, cx),
                                "enter" => this.activate_selection(cx),
                                _ => {}
                            }
                        },
                    ))
                    .child(header)
                    .child(
                        v_virtual_list(
                            cx.entity(),
                            "catalog-list",
                            item_sizes,
                            |this: &mut Shell,
                             range: Range<usize>,
                             _: &mut Window,
                             cx: &mut Context<Shell>| {
                                let Catalog::Ready { apps, .. } = &this.catalog else {
                                    return Vec::new();
                                };
                                let theme = cx.theme().clone();
                                let advanced = this.preferences.advanced();
                                let visible = this.visible.clone();
                                range
                                    .filter_map(|index| {
                                        let original = *visible.get(index)?;
                                        let app = apps.get(original)?;
                                        let selected = this.selected == Some(index);
                                        Some(
                                            Shell::row_element(
                                                app,
                                                original,
                                                advanced,
                                                this.language,
                                                selected,
                                                &theme,
                                                cx,
                                            )
                                            .into_any_element(),
                                        )
                                    })
                                    .collect::<Vec<AnyElement>>()
                            },
                        )
                        .track_scroll(&self.list_scroll)
                        .flex_1()
                        .min_h_0(),
                    )
                    .into_any_element()
            }
            Catalog::Ready { query, .. } => empty_pane(
                theme,
                i18n::fill(
                    self.t("No packages matched \"{query}\"."),
                    &[("query", query)],
                ),
            ),
            Catalog::Loading { query } => empty_pane(
                theme,
                i18n::fill(self.t("Searching \"{query}\"…"), &[("query", query)]),
            ),
            Catalog::Failed { message, .. } => empty_pane(theme, message.clone()),
            Catalog::Idle => self.render_collections(theme, cx),
        }
    }
}

/// Shifts a maintenance window by whole hours, wrapping at midnight and keeping
/// its length. A degenerate window is treated as the default two hours.
fn shifted_window(start: u16, end: u16, delta_hours: i32) -> Option<(u16, u16)> {
    let start = i32::from(start);
    let length = (i32::from(end) - start).rem_euclid(24 * 60);
    let length = if length == 0 { 2 * 60 } else { length };
    let new_start = (start + delta_hours * 60).rem_euclid(24 * 60);
    let new_end = (new_start + length).rem_euclid(24 * 60);
    Some((u16::try_from(new_start).ok()?, u16::try_from(new_end).ok()?))
}

/// Moves a keyboard cursor inside a list of `len` rows, clamping at both ends.
fn advance_selection(current: Option<usize>, len: usize, delta: isize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    Some(match current {
        None if delta > 0 => 0,
        None => len - 1,
        Some(position) => (position as isize + delta).clamp(0, len as isize - 1) as usize,
    })
}

/// Only absolute http(s) links from source metadata may be handed to the OS.
fn is_openable_url(value: &str) -> bool {
    let lower = value.trim().to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://")) && !lower.contains(' ')
}

/// Official, documented recovery path for one package manager.
/// What a record's state means to a reader: a finished success is not the same
/// news as a failure, and a pass that has not finished is not news yet.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TaskTone {
    Positive,
    Negative,
    Busy,
    Neutral,
}

fn task_tone(state: &str) -> TaskTone {
    match state {
        "succeeded" => TaskTone::Positive,
        "failed" => TaskTone::Negative,
        "running" | "queued" => TaskTone::Busy,
        // A result Arca could not verify is neither good news nor a failure.
        "unverified" => TaskTone::Neutral,
        _ => TaskTone::Neutral,
    }
}

/// What starting from scratch costs, for a provider that is missing or broken:
/// the prerequisite, the change it makes, and the official step. The probe's
/// own message leads, so the user reads why before what.
fn setup_lines(language: Language, label: &str, message: &str) -> Vec<String> {
    let mut lines = vec![message.to_owned()];
    for english in match label {
        "WinGet" => [
            "Prerequisite: nothing to sign in to; App Installer itself ships from Microsoft.",
            "What changes: the App Installer package is installed or repaired for this device.",
            "Official step: open the Store page for product 9NBLGGH4NNS1 and choose Install.",
        ],
        // The Store is not a second manager to install: it is reached through
        // the same App Installer, so its row says so rather than repeating
        // the WinGet story under a different heading.
        "Store" => [
            "Prerequisite: App Installer, which Arca also uses to reach the Store.",
            "What changes: the App Installer package is installed or repaired for this device.",
            "Official step: open the Store page for product 9NBLGGH4NNS1 and choose Install.",
        ],
        "Scoop" => [
            "Prerequisite: PowerShell 5.1 or later; no administrator rights are needed.",
            "What changes: only your own profile gets a scoop directory and a per-user execution policy.",
            "Official step: Set-ExecutionPolicy RemoteSigned -Scope CurrentUser; irm get.scoop.sh | iex",
        ],
        _ => ["", "", ""],
    } {
        if !english.is_empty() {
            lines.push(i18n::tr(language, english).to_owned());
        }
    }
    lines
}

/// Human-readable name of a package source provider.
/// One mapping group: its label, origin and exact member identities.
fn mapping_group_row(
    theme: &Theme,
    group: &MappingGroup,
    origin: &'static str,
) -> impl IntoElement + use<> {
    let members = group
        .members
        .iter()
        .map(|member| {
            format!(
                "{}:{}:{}",
                member.provider.as_str(),
                member.source.as_str(),
                member.id.as_str()
            )
        })
        .collect::<Vec<_>>()
        .join("  ·  ");
    v_flex()
        .max_w(px(640.))
        .gap_1()
        .py_1()
        .child(
            h_flex()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .child(group.label.clone()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!("{origin} · {}", group.provenance)),
                ),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(members),
        )
}

/// The packages a curated collection references, named so the card says what it
/// actually contains instead of only how many entries it has.
fn collection_names(
    language: Language,
    collection: &crate::shell::Collection,
    theme: &Theme,
) -> AnyElement {
    let mut row = h_flex().flex_wrap().gap_2().pt_1();
    for entry in collection.packages().iter().take(SHOWN_COLLECTION_PACKAGES) {
        row = row.child(
            h_flex()
                .items_center()
                .gap_1()
                .px_2()
                .py_1()
                .rounded(px(6.))
                .bg(theme.secondary.opacity(0.5))
                .child(div().text_xs().child(entry.name().to_owned()))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(provider_label(language, entry.package().provider)),
                ),
        );
    }
    let hidden = collection
        .packages()
        .len()
        .saturating_sub(SHOWN_COLLECTION_PACKAGES);
    if hidden > 0 {
        row = row.child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .px_2()
                .py_1()
                .child(i18n::fill(
                    i18n::tr(language, "+{count} more"),
                    &[("count", &hidden.to_string())],
                )),
        );
    }
    row.into_any_element()
}

/// How many package names a collection card spells out before it counts the rest.
const SHOWN_COLLECTION_PACKAGES: usize = 6;

fn provider_label(language: Language, provider: ProviderKind) -> &'static str {
    i18n::tr(
        language,
        match provider {
            ProviderKind::Winget => "WinGet community",
            ProviderKind::MsStore => "Microsoft Store",
            ProviderKind::Scoop => "Scoop",
        },
    )
}

/// A labelled detail field: muted caption above its value.
/// Builds the official Store product page URL, accepting only product ids made
/// of ASCII letters and digits so nothing else can be spliced into the scheme.
/// The official page a missing manager is set up from.
///
/// Arca opens this page; it never runs the installer behind it. WinGet and the
/// Store both come from App Installer, whose single official distribution is its
/// Store listing, and Scoop's own site is the only published way to install it.
fn setup_page(label: &str) -> Option<String> {
    match label {
        "WinGet" | "Store" => store_page_url("9NBLGGH4NNS1"),
        "Scoop" => Some("https://scoop.sh/".to_owned()),
        _ => None,
    }
}

fn store_page_url(product_id: &str) -> Option<String> {
    let valid = !product_id.is_empty()
        && product_id.len() <= 32
        && product_id.chars().all(|c| c.is_ascii_alphanumeric());
    valid.then(|| format!("ms-windows-store://pdp/?ProductId={product_id}"))
}

fn meta_line(theme: &Theme, label: &'static str, value: String) -> AnyElement {
    v_flex()
        .gap_1()
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.muted_foreground)
                .child(label),
        )
        .child(div().text_sm().child(value))
        .into_any_element()
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or_default()
}

fn cache_age(language: Language, now: u64, observed: u64) -> String {
    let seconds = now.saturating_sub(observed);
    match seconds {
        0..=59 => i18n::tr(language, "just now").to_owned(),
        60..=3_599 => i18n::fill(
            i18n::tr(language, "{minutes} min ago"),
            &[("minutes", &(seconds / 60).to_string())],
        ),
        3_600..=86_399 => i18n::fill(
            i18n::tr(language, "{hours} h ago"),
            &[("hours", &(seconds / 3_600).to_string())],
        ),
        _ => i18n::fill(
            i18n::tr(language, "{days} d ago"),
            &[("days", &(seconds / 86_400).to_string())],
        ),
    }
}

/// A muted, centered message for an empty or pending pane.
/// Whether one observed installation belongs in the Library list.
///
/// Instances are never deduplicated: the same package installed for a user and
/// for all users is two observed installations, and the list must show both.
/// The rows a curated collection can honestly offer here.
///
/// Entries whose source is missing stay out, and their sources are reported so
/// the count in the header never promises more than the machine can install.
fn curated_selection(
    collection: &Collection,
    ready: &[ProviderKind],
) -> (Vec<CatalogApp>, Vec<&'static str>) {
    let mut apps = Vec::with_capacity(collection.packages().len());
    let mut skipped: Vec<&'static str> = Vec::new();
    for entry in collection.packages() {
        let package = entry.package();
        if !ready.contains(&package.provider) {
            let label = catalog::label_of(package.provider);
            if !skipped.contains(&label) {
                skipped.push(label);
            }
            continue;
        }
        if let Ok(app) = CatalogApp::new(entry.name().to_owned(), vec![package.clone()]) {
            apps.push(app);
        }
    }
    (apps, skipped)
}

/// The indices of the installations the list shows, in source order.
fn library_rows(
    instances: &[InstalledInstance],
    filter: LibraryFilter,
    updates: &Updates,
    policy: &UpdatePolicy,
    query: &str,
) -> Vec<usize> {
    instances
        .iter()
        .enumerate()
        .filter(|(_, instance)| {
            instance_visible(instance, filter, updates, policy)
                && instance_matches_query(instance, query)
        })
        .map(|(index, _)| index)
        .collect()
}

fn instance_visible(
    instance: &InstalledInstance,
    filter: LibraryFilter,
    updates: &Updates,
    policy: &UpdatePolicy,
) -> bool {
    match filter {
        LibraryFilter::All => true,
        LibraryFilter::Updates => match updates {
            // Compare the exact source-qualified identity: another provider may
            // use the same native id for a different package.
            Updates::Ready(rows) => rows
                .iter()
                .any(|row| UpdateTarget::of(&row.update.instance) == UpdateTarget::of(instance)),
            _ => false,
        },
        LibraryFilter::Excluded => policy.is_excluded(&UpdateTarget::of(instance)),
    }
}

/// What Escape means right now; a pending confirmation always wins.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum EscapeAction {
    CancelConfirmation,
    CloseDetails,
    Nothing,
}

fn escape_action(confirming: bool, detail_open: bool) -> EscapeAction {
    if confirming {
        EscapeAction::CancelConfirmation
    } else if detail_open {
        EscapeAction::CloseDetails
    } else {
        EscapeAction::Nothing
    }
}

/// Whether a Library row may offer an uninstall for this source.
///
/// A source whose adapter cannot uninstall must not present the operation at
/// all; the consent card would otherwise promise something it cannot do.
fn uninstall_available(provider: ProviderKind) -> bool {
    arca_providers::declared_capabilities(provider).uninstall
}

fn empty_pane(theme: &Theme, message: impl Into<gpui_kit::SharedString>) -> AnyElement {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .px(px(24.))
        .child(
            div()
                .max_w(px(560.))
                .text_sm()
                .text_center()
                .text_color(theme.muted_foreground)
                .child(message.into()),
        )
        .into_any_element()
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Times the build of this view when `ARCA_FRAME_LOG` names a file.
        let _frame = crate::frames::FrameTimer::start();
        if self.focus_results && self.section == Section::Discover && !self.visible.is_empty() {
            self.focus_results = false;
            window.focus(&self.list_focus, cx);
        } else if self.focus_results {
            // Nothing to hand the keys to yet: keep them where the reader is.
            self.focus_results = false;
        }
        if self.restore_focus {
            self.restore_focus = false;
            if self.section == Section::Discover && !self.visible.is_empty() {
                window.focus(&self.list_focus, cx);
            } else {
                let handle = self.search.read(cx).focus_handle(cx);
                window.focus(&handle, cx);
            }
        }
        let theme = cx.theme().clone();
        let sidebar = self.render_sidebar(&theme, cx);
        let header = self.render_header(&theme, cx);
        let list = self.render_list(&theme, cx);

        let mut main = v_flex().flex_1().min_w_0().h_full().child(
            v_flex()
                .w_full()
                .px(px(24.))
                .pt(px(20.))
                .pb(px(12.))
                .gap_2()
                .child(header),
        );
        // A build older than the tested one keeps working, but the reader is
        // told rather than left to discover it.
        if let Some(notice) = self.unsupported_build_notice() {
            main = main.child(
                div().w_full().px(px(24.)).child(
                    div()
                        .rounded(px(6.))
                        .border_1()
                        .border_color(theme.warning)
                        .bg(theme.secondary.opacity(0.4))
                        .px(px(12.))
                        .py(px(8.))
                        .text_xs()
                        .text_color(theme.warning)
                        .child(notice),
                ),
            );
        }
        let main = main.child(div().flex_1().min_h_0().w_full().child(list));

        let detail = self.render_detail(&theme, cx);
        let has_detail = !matches!(self.detail, Detail::Closed);
        let operation_bar = self.render_operation_bar(&theme, cx);
        let has_operation_bar = !matches!(self.action, Action::None);

        div()
            .relative()
            .size_full()
            .child(
                h_flex()
                    .id("shell-root")
                    .size_full()
                    .text_color(theme.foreground)
                    .on_action(cx.listener(
                        |this: &mut Shell,
                         _: &OpenSettings,
                         _: &mut Window,
                         cx: &mut Context<Shell>| {
                            this.open_section(Section::Settings, cx);
                        },
                    ))
                    .on_action(cx.listener(
                        |this: &mut Shell,
                         _: &FocusSearch,
                         window: &mut Window,
                         cx: &mut Context<Shell>| {
                            let handle = this.search.read(cx).focus_handle(cx);
                            handle.focus(window, cx);
                        },
                    ))
                    .on_key_down(cx.listener(
                        |this: &mut Shell,
                         event: &KeyDownEvent,
                         _: &mut Window,
                         cx: &mut Context<Shell>| {
                            if event.keystroke.key != "escape" {
                                return;
                            }
                            // Escape must reach this even when a button holds focus:
                            // a pending confirmation is the one thing it cancels first.
                            match escape_action(
                                matches!(this.action, Action::Confirming { .. }),
                                !matches!(this.detail, Detail::Closed),
                            ) {
                                EscapeAction::CancelConfirmation => this.cancel_action(cx),
                                EscapeAction::CloseDetails => this.close_details(cx),
                                EscapeAction::Nothing => {}
                            }
                        },
                    ))
                    .child(sidebar)
                    .child(main)
                    .when(has_detail, |row| row.child(detail)),
            )
            .when(has_operation_bar, |root| {
                root.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .px(px(24.))
                        .pb(px(16.))
                        .child(operation_bar),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CacheSpool, DetailOffer, EscapeAction, Language, LibraryFilter, PlanKey, SearchDisplay,
        Section, TaskTone, Updates, advance_selection, curated_selection, detail_offer,
        escape_action, installed_in, instance_visible, is_openable_url, lists_to_reload,
        search_display, setup_lines, setup_page, shifted_window, store_page_url, task_tone,
        uninstall_available,
    };
    use arca_core::{
        InstallScope, InstalledInstance, Ownership, PackageId, PackageRef, ProviderCapabilities,
        ProviderKind, SourceId, UpdatePolicy, UpdateTarget,
    };
    use arca_storage::CatalogCache;

    #[test]
    fn a_row_is_found_by_the_name_the_manager_reported() {
        let mut installed = instance(InstallScope::User);
        installed.package = PackageRef::new(
            ProviderKind::Winget,
            SourceId::new("winget").expect("static source"),
            PackageId::new("7zip.7zip").expect("static id"),
        );
        installed.display_name = Some("7-Zip 24.09 (x64)".to_owned());
        assert!(super::instance_matches_query(&installed, "7-zip"));
        assert!(super::instance_matches_query(&installed, "7zip"));
        assert!(!super::instance_matches_query(&installed, "git"));
    }

    fn instance(scope: InstallScope) -> InstalledInstance {
        InstalledInstance {
            display_name: None,
            package: PackageRef::new(
                ProviderKind::Winget,
                SourceId::new("winget").unwrap(),
                PackageId::new("Git.Git").unwrap(),
            ),
            installed_version: "2.47.1".to_owned(),
            scope,
            ownership: Ownership::Observed {
                provider: ProviderKind::Winget,
            },
        }
    }

    fn update_row(instance: InstalledInstance) -> super::UpdateRow {
        super::UpdateRow {
            decision: arca_core::Decision::Skipped {
                target: UpdateTarget::of(&instance),
                reason: arca_core::SkipReason::UnknownOwnership,
            },
            update: arca_core::AvailableUpdate {
                instance,
                available_version: "2.48.0".to_owned(),
            },
        }
    }

    #[test]
    fn the_library_search_matches_the_package_id_case_insensitively() {
        let instance = instance(InstallScope::User);
        assert!(super::instance_matches_query(&instance, ""));
        assert!(super::instance_matches_query(&instance, "  "));
        assert!(super::instance_matches_query(&instance, "git"));
        assert!(super::instance_matches_query(&instance, "GIT.GIT"));
        assert!(!super::instance_matches_query(&instance, "ripgrep"));
    }

    #[test]
    fn a_plan_is_only_rebuilt_when_its_inputs_move() {
        let policy = UpdatePolicy::default();
        let first = PlanKey {
            instances: 3,
            updates: 2,
            minute: 600,
            policy: policy.clone(),
        };
        assert_eq!(
            first.clone(),
            PlanKey {
                instances: 3,
                updates: 2,
                minute: 600,
                policy: policy.clone()
            },
            "the same state must reuse the cached plan"
        );
        let mut ticked = first.clone();
        ticked.minute += 1;
        assert_ne!(first, ticked, "a new minute re-evaluates the windows");
        let mut excluded = first.clone();
        excluded.policy = UpdatePolicy::default();
        excluded
            .policy
            .exclude(UpdateTarget::of_ref(&instance(InstallScope::User).package));
        assert_ne!(first, excluded, "a policy change must not reuse the plan");
    }

    #[test]
    fn a_failed_search_falls_back_to_the_cache_or_says_why() {
        use crate::catalog::{SearchOutcome, SourceFailure};
        use arca_core::{CatalogApp, PackageId, PackageRef, ProviderKind, SourceId};
        use arca_storage::CachedSearch;

        let app = || {
            CatalogApp::new(
                "Git",
                vec![PackageRef::new(
                    ProviderKind::Winget,
                    SourceId::new("winget").expect("source"),
                    PackageId::new("Git.Git").expect("id"),
                )],
            )
            .expect("app")
        };
        let failure = || SourceFailure {
            label: "WinGet",
            message: "winget exited with Some(1)".to_owned(),
        };

        // Nothing new, but a snapshot of this query exists: show it, age included.
        let cached = CachedSearch {
            observed_at_unix: 1_700_000_000,
            apps: vec![app()],
        };
        let display = search_display(
            SearchOutcome {
                query: "git".to_owned(),
                apps: Vec::new(),
                failures: vec![failure()],
            },
            Some(cached),
        );
        match display {
            SearchDisplay::Results {
                apps,
                failures,
                cached_at,
            } => {
                assert_eq!(apps.len(), 1);
                assert_eq!(failures.len(), 1);
                assert_eq!(cached_at, Some(1_700_000_000));
            }
            other => panic!("expected cached results, got {other:?}"),
        }

        // Nothing new and nothing cached: name the sources, never an empty list.
        let display = search_display(
            SearchOutcome {
                query: "git".to_owned(),
                apps: Vec::new(),
                failures: vec![failure()],
            },
            None,
        );
        assert_eq!(
            display,
            SearchDisplay::Failed("WinGet: winget exited with Some(1)".to_owned())
        );

        // Fresh results are shown as they are, with no cache age attached.
        let display = search_display(
            SearchOutcome {
                query: "git".to_owned(),
                apps: vec![app()],
                failures: Vec::new(),
            },
            Some(CachedSearch {
                observed_at_unix: 1,
                apps: vec![app(), app()],
            }),
        );
        match display {
            SearchDisplay::Results {
                apps,
                failures,
                cached_at,
            } => {
                assert_eq!(apps.len(), 1);
                assert!(failures.is_empty());
                assert_eq!(cached_at, None);
            }
            other => panic!("expected fresh results, got {other:?}"),
        }
    }

    #[test]
    fn the_newest_cache_snapshot_is_the_one_a_writer_saves() {
        let spool = CacheSpool::default();
        let mut older = CatalogCache::default();
        older.record_search("older", 1, &[]);
        let mut newer = CatalogCache::default();
        newer.record_search("newer", 2, &[]);

        assert!(spool.queue(older), "the first save must start a writer");
        assert!(
            !spool.queue(newer),
            "a second save must not start a second writer"
        );

        let saved = spool.take().expect("one snapshot is waiting");
        assert_eq!(saved.search_count(), 1, "only the newest survives");
        assert!(saved.cached_search("newer").is_some());
        assert!(
            saved.cached_search("older").is_none(),
            "the superseded snapshot must never be the one written"
        );
        assert!(spool.take().is_none(), "the superseded snapshot is gone");
        assert!(
            !spool.finish(),
            "with nothing queued the writer stops instead of spinning"
        );
    }

    #[test]
    fn a_curated_collection_hides_what_its_source_cannot_offer_here() {
        let collections =
            arca_storage::bundled_collections().expect("the shipped collections must parse");
        let everyday = collections
            .first()
            .expect("the shipped file has at least one collection");
        let (all, skipped) = curated_selection(
            everyday,
            &[
                ProviderKind::Winget,
                ProviderKind::MsStore,
                ProviderKind::Scoop,
            ],
        );
        assert_eq!(all.len(), everyday.packages().len());
        assert!(skipped.is_empty());

        let (without_winget, skipped) = curated_selection(everyday, &[ProviderKind::Scoop]);
        assert_eq!(without_winget.len(), 0);
        assert_eq!(skipped, vec!["WinGet"], "the missing source is named once");
    }

    #[test]
    fn the_visible_rows_are_the_indices_the_list_renders() {
        let git = instance(InstallScope::User);
        let mut scoop = instance(InstallScope::User);
        scoop.package = PackageRef::new(
            ProviderKind::Scoop,
            SourceId::new("main").unwrap(),
            PackageId::new("brotli").unwrap(),
        );
        let instances = vec![git, scoop];
        let policy = UpdatePolicy::default();
        assert_eq!(
            super::library_rows(&instances, LibraryFilter::All, &Updates::Idle, &policy, ""),
            vec![0, 1]
        );
        assert_eq!(
            super::library_rows(
                &instances,
                LibraryFilter::All,
                &Updates::Idle,
                &policy,
                "brot"
            ),
            vec![1],
            "the row list must follow the query, not the full inventory"
        );
        assert_eq!(
            super::library_rows(
                &instances,
                LibraryFilter::Updates,
                &Updates::Idle,
                &policy,
                ""
            ),
            Vec::<usize>::new(),
            "an unresolved check hides nothing by pretending a match"
        );
    }

    #[test]
    fn the_updates_filter_matches_the_exact_source_not_the_bare_id() {
        let winget = instance(InstallScope::User);
        let mut scoop = instance(InstallScope::User);
        scoop.package = PackageRef::new(
            ProviderKind::Scoop,
            SourceId::new("main").unwrap(),
            PackageId::new("Git.Git").unwrap(),
        );
        let updates = Updates::Ready(vec![update_row(winget.clone())]);
        assert!(instance_visible(
            &winget,
            LibraryFilter::Updates,
            &updates,
            &UpdatePolicy::default()
        ));
        assert!(
            !instance_visible(
                &scoop,
                LibraryFilter::Updates,
                &updates,
                &UpdatePolicy::default()
            ),
            "the same native id from another provider is a different package"
        );
    }

    #[test]
    fn only_the_visible_update_list_reloads_after_an_operation() {
        // The library always re-reads, because ownership decides what its rows
        // may offer. The update list re-checks only when it is on screen; a
        // hidden one reloads when it is next opened.
        assert_eq!(lists_to_reload(Section::Updates), (true, true));
        assert_eq!(lists_to_reload(Section::Library), (true, false));
        assert_eq!(lists_to_reload(Section::Discover), (true, false));
        assert_eq!(lists_to_reload(Section::Tasks), (true, false));
        assert_eq!(lists_to_reload(Section::Settings), (true, false));
    }

    #[test]
    fn a_state_earns_the_colour_its_news_deserves() {
        assert_eq!(task_tone("succeeded"), TaskTone::Positive);
        assert_eq!(task_tone("failed"), TaskTone::Negative);
        assert_eq!(task_tone("unverified"), TaskTone::Neutral);
        assert_eq!(task_tone("running"), TaskTone::Busy);
        assert_eq!(task_tone("queued"), TaskTone::Busy);
        assert_eq!(task_tone("waiting"), TaskTone::Neutral);
        assert_eq!(task_tone("canceled"), TaskTone::Neutral);
    }

    #[test]
    fn a_missing_manager_offers_the_page_it_is_installed_from() {
        // One click, no silent install: WinGet and the Store come from App
        // Installer's own listing, and Scoop publishes only its own site.
        assert_eq!(
            setup_page("WinGet").as_deref(),
            Some("ms-windows-store://pdp/?ProductId=9NBLGGH4NNS1")
        );
        assert_eq!(setup_page("Store"), setup_page("WinGet"));
        assert_eq!(setup_page("Scoop").as_deref(), Some("https://scoop.sh/"));
        assert_eq!(setup_page("Something"), None);
    }

    #[test]
    fn a_missing_manager_shows_why_then_what_it_costs() {
        // The probe's own message leads; each provider then states the
        // prerequisite, the change and the official step, in the chosen
        // language, so a user never reads a bare "Missing".
        let winget = setup_lines(Language::En, "WinGet", "App Installer was not found.");
        assert_eq!(winget.len(), 4);
        assert_eq!(winget[0], "App Installer was not found.");
        assert!(winget[2].starts_with("What changes:"));
        assert!(winget[3].contains("9NBLGGH4NNS1"));

        let scoop = setup_lines(Language::ZhCn, "Scoop", "Scoop was not found.");
        assert_eq!(scoop.len(), 4);
        assert!(scoop[3].contains("get.scoop.sh"));

        let unknown = setup_lines(Language::En, "Something", "Broken.");
        assert_eq!(unknown, vec!["Broken.".to_owned()]);
    }

    #[test]
    fn duplicate_scopes_are_two_rows_and_share_one_exclusion() {
        let user = instance(InstallScope::User);
        let machine = instance(InstallScope::Machine);
        let policy = UpdatePolicy::default();
        assert!(instance_visible(
            &user,
            LibraryFilter::All,
            &Updates::Idle,
            &policy
        ));
        assert!(instance_visible(
            &machine,
            LibraryFilter::All,
            &Updates::Idle,
            &policy
        ));
        assert!(!instance_visible(
            &user,
            LibraryFilter::Updates,
            &Updates::Idle,
            &policy
        ));

        let mut excluded = UpdatePolicy::default();
        excluded.exclude(UpdateTarget::of(&user));
        assert!(instance_visible(
            &user,
            LibraryFilter::Excluded,
            &Updates::Idle,
            &excluded
        ));
        assert!(
            instance_visible(&machine, LibraryFilter::Excluded, &Updates::Idle, &excluded),
            "an exclusion targets the package, so the other scope shows too"
        );
    }

    #[test]
    fn selection_starts_and_clamps_within_the_list() {
        assert_eq!(advance_selection(None, 0, 1), None);
        assert_eq!(advance_selection(None, 3, 1), Some(0));
        assert_eq!(advance_selection(None, 3, -1), Some(2));
        assert_eq!(advance_selection(Some(0), 3, -1), Some(0));
        assert_eq!(advance_selection(Some(2), 3, 1), Some(2));
        assert_eq!(advance_selection(Some(1), 3, 1), Some(2));
    }

    #[test]
    fn maintenance_window_shifts_with_wrap_around() {
        assert_eq!(shifted_window(180, 300, 1), Some((240, 360)));
        assert_eq!(shifted_window(180, 300, -1), Some((120, 240)));
        assert_eq!(shifted_window(60, 180, -2), Some((1380, 60)));
        assert_eq!(shifted_window(180, 180, 1), Some((240, 360)));
    }

    #[test]
    fn store_pages_only_accept_alphanumeric_product_ids() {
        assert_eq!(
            store_page_url("9NKSQGP7F2NH").as_deref(),
            Some("ms-windows-store://pdp/?ProductId=9NKSQGP7F2NH")
        );
        assert_eq!(store_page_url("9NKS QGP7"), None);
        assert_eq!(store_page_url("x&y"), None);
        assert_eq!(store_page_url(""), None);
    }

    fn capabilities(install: bool, update: bool) -> ProviderCapabilities {
        ProviderCapabilities {
            probe: true,
            search: true,
            details: true,
            list_installed: true,
            check_updates: update,
            install,
            update,
            uninstall: false,
            version_pinning: false,
        }
    }

    #[test]
    fn the_installed_lookup_is_source_qualified() {
        let winget = instance(InstallScope::User);
        let mut scoop = instance(InstallScope::User);
        scoop.package = PackageRef::new(
            ProviderKind::Scoop,
            SourceId::new("main").unwrap(),
            PackageId::new("Git.Git").unwrap(),
        );
        let list = vec![winget.clone(), scoop.clone()];
        assert_eq!(installed_in(&list, &winget.package), Some(&winget));
        assert_eq!(
            installed_in(&list, &scoop.package),
            Some(&scoop),
            "the scoop package must not be found through the winget entry"
        );
        let absent = PackageRef::new(
            ProviderKind::Winget,
            SourceId::new("winget").unwrap(),
            PackageId::new("GitHub.cli").unwrap(),
        );
        assert_eq!(installed_in(&list, &absent), None);
    }

    #[test]
    fn an_installed_package_is_offered_an_update_never_a_second_install() {
        assert_eq!(
            detail_offer(Some("1.2.1"), Some("1.3.0"), &capabilities(true, true)),
            DetailOffer::Update
        );
        assert_eq!(
            detail_offer(Some("1.2.1"), Some("1.2.1"), &capabilities(true, true)),
            DetailOffer::UpToDate,
            "the same version twice is not an update"
        );
        assert_eq!(
            detail_offer(Some("1.2.1"), None, &capabilities(true, true)),
            DetailOffer::Update,
            "an unknown offer leaves the update path available"
        );
        assert_eq!(
            detail_offer(Some("1.2.1"), Some("1.3.0"), &capabilities(true, false)),
            DetailOffer::ReadOnlyInstalled,
            "scoop installs are not updated by scoop in this build"
        );
        assert_eq!(
            detail_offer(None, Some("1.3.0"), &capabilities(true, true)),
            DetailOffer::Install
        );
        assert_eq!(
            detail_offer(None, None, &capabilities(false, false)),
            DetailOffer::ReadOnly
        );
    }

    #[test]
    fn escape_cancels_a_confirmation_before_it_closes_the_pane() {
        assert_eq!(escape_action(true, true), EscapeAction::CancelConfirmation);
        assert_eq!(escape_action(true, false), EscapeAction::CancelConfirmation);
        assert_eq!(escape_action(false, true), EscapeAction::CloseDetails);
        assert_eq!(escape_action(false, false), EscapeAction::Nothing);
    }

    #[test]
    fn a_row_only_offers_uninstall_when_the_source_can() {
        assert!(uninstall_available(ProviderKind::Winget));
        assert!(uninstall_available(ProviderKind::Scoop));
        assert!(!uninstall_available(ProviderKind::MsStore));
    }

    #[test]
    fn only_absolute_web_links_are_openable() {
        assert!(is_openable_url("https://gitforwindows.org/"));
        assert!(is_openable_url("HTTP://example.com/app"));
        assert!(!is_openable_url("javascript:alert(1)"));
        assert!(!is_openable_url("file:///C:/Windows"));
        assert!(!is_openable_url("https://example.com/a b"));
        assert!(!is_openable_url("ftp://example.com"));
    }
}
