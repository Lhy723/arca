//! Simple shell: sidebar navigation, search input, virtualized results, theme
//! switching and window material selection.
//!
//! Search runs the read-only WinGet adapter off the UI thread. Rows are real
//! community-source results; this shell never installs, updates or removes
//! anything.

use std::ops::Range;
use std::rc::Rc;

use arca_core::{
    AvailableUpdate, CatalogApp, CatalogDetails, ChoiceReason, Consent, Decision, IdentityRegistry,
    InstallScope, InstalledInstance, OperationKind, OperationRequest, Ownership, PackageRef,
    ProviderCapabilities, ProviderHealth, ProviderKind, Selection, SourceKey, UpdateInteractions,
    UpdateTarget, select,
};
use arca_runtime::{AuditRecord, PassPaths};
use arca_service::{JobOutcome, OperationService};

use crate::clock;
use arca_storage::{CatalogCache, CatalogStore, Collection, PreferenceStore, Preferences};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::sidebar::{
    Sidebar, SidebarGroup, SidebarMenu, SidebarMenuItem, SidebarToggleButton,
};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{
    ActiveTheme as _, Icon, Sizable as _, Theme, ThemeMode, VirtualListScrollHandle, h_flex,
    v_flex, v_virtual_list,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::catalog;
use crate::material::Material;
use crate::sources::Source;

/// Top-level navigation destinations of the shell.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Discover,
    Library,
    Updates,
    Tasks,
    Settings,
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

fn nav_item(section: Section, active: bool, cx: &mut Context<Shell>) -> SidebarMenuItem {
    SidebarMenuItem::new(section.label())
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

/// The selected offering's detail pane.
enum Detail {
    Closed,
    Loading {
        package: PackageRef,
    },
    Ready {
        details: CatalogDetails,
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
enum Action {
    None,
    Confirming {
        request: OperationRequest,
        offered_version: Option<String>,
    },
    Running {
        request: OperationRequest,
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

/// Durable maintenance records for the tasks section.
enum Tasks {
    Idle,
    Loading,
    Ready(Vec<AuditRecord>),
    Failed(String),
}

/// Read-only installed inventory for the library section.
enum Library {
    Idle,
    Loading,
    Ready {
        instances: Vec<InstalledInstance>,
        /// When this inventory came from the offline cache.
        cached_at: Option<u64>,
    },
    Failed(String),
}

pub(crate) struct Shell {
    section: Section,
    collapsed: bool,
    dark: bool,
    material: Material,
    search: Entity<InputState>,
    _search_subscription: Subscription,
    catalog: Catalog,
    health: Health,
    detail: Detail,
    action: Action,
    library: Library,
    updates: Updates,
    tasks: Tasks,
    /// Incremented per submitted search; completions for older queries are dropped.
    generation: u64,
    /// Incremented per opened detail; stale details never replace a newer one.
    detail_generation: u64,
    item_sizes: Rc<Vec<Size<Pixels>>>,
    list_scroll: VirtualListScrollHandle,
    /// Identity mappings used to group offerings from different sources.
    registry: IdentityRegistry,
    /// Source ranking and per-app overrides, loaded from user preferences.
    preferences: Preferences,
    /// Why persisted preferences could not be loaded, if they could not.
    preference_warning: Option<String>,
    /// Last observed searches and inventory, usable while sources are offline.
    cache: CatalogCache,
    /// Where the cache is written; `None` when no local app data directory exists.
    cache_store: Option<CatalogStore>,
    preference_store: Option<PreferenceStore>,
    /// Why the cache could not be loaded or cannot be persisted.
    cache_warning: Option<String>,
    /// Bundled editorial collections shown on the empty Discover pane.
    collections: Vec<Collection>,
    /// Title of the collection currently shown, if any.
    curated: Option<String>,
    /// Outcome of the last dry maintenance pass started from this window.
    pass_note: Option<String>,
    /// Confirmation shown in Settings after a local maintenance action.
    settings_note: Option<String>,
}

impl Shell {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search WinGet, Store and Scoop…"));
        let subscription = cx.subscribe(
            &search,
            |this: &mut Shell,
             _: Entity<InputState>,
             event: &InputEvent,
             cx: &mut Context<Shell>| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.search_now(cx);
                }
            },
        );

        let bundled = arca_storage::bundled_mappings();
        let registry = bundled.registry().clone();
        let (preferences, preference_store, preference_warning) =
            match PreferenceStore::default_location() {
                Some(store) => match store.load() {
                    Ok(preferences) => (preferences, Some(store), None),
                    Err(error) => (Preferences::default(), Some(store), Some(error.to_string())),
                },
                None => (
                    Preferences::default(),
                    None,
                    Some(
                        "No user profile directory was found; preferences will not persist.".into(),
                    ),
                ),
            };
        let cache_store = CatalogStore::default_location();
        let (cache, cache_warning) = match &cache_store {
            Some(store) => match store.load() {
                Ok(cache) => (cache, None),
                Err(error) => (CatalogCache::default(), Some(error.to_string())),
            },
            None => (
                CatalogCache::default(),
                Some("No local app data directory was found; offline results are disabled.".into()),
            ),
        };

        let (collections, collections_warning) = match arca_storage::bundled_collections() {
            Ok(collections) => (collections, None),
            Err(error) => (
                Vec::new(),
                Some(format!("Curated collections could not be loaded: {error}")),
            ),
        };
        let mut shell = Self {
            section: Section::Discover,
            collapsed: false,
            dark: false,
            material: Material::Solid,
            search,
            _search_subscription: subscription,
            catalog: Catalog::Idle,
            health: Health::Probing,
            detail: Detail::Closed,
            action: Action::None,
            library: Library::Idle,
            updates: Updates::Idle,
            tasks: Tasks::Idle,
            generation: 0,
            detail_generation: 0,
            item_sizes: catalog::item_sizes(0),
            list_scroll: VirtualListScrollHandle::new(),
            registry,
            preferences,
            preference_warning,
            cache,
            cache_store,
            preference_store,
            cache_warning,
            collections,
            curated: None,
            pass_note: None,
            settings_note: None,
        };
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
        let task = cx.background_executor().spawn(async { catalog::probe() });
        cx.spawn(async move |this, cx| {
            let health = task.await;
            let _ = this.update(cx, |shell: &mut Shell, cx| {
                shell.health = Health::Known(health);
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
        self.curated = None;
        self.generation += 1;
        let generation = self.generation;
        self.catalog = Catalog::Loading {
            query: query.clone(),
        };
        self.item_sizes = catalog::item_sizes(0);
        cx.notify();

        let registry = self.registry.clone();
        let task = cx
            .background_executor()
            .spawn(async move { catalog::search(query, &registry) });
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            let _ = this.update(cx, |shell: &mut Shell, cx| {
                if shell.generation != generation {
                    return;
                }
                if outcome.apps.is_empty() && !outcome.failures.is_empty() {
                    if let Some(cached) = shell.cache.cached_search(&outcome.query) {
                        shell.item_sizes = catalog::item_sizes(cached.apps.len());
                        shell.list_scroll.scroll_to_item(0, ScrollStrategy::Top);
                        shell.catalog = Catalog::Ready {
                            query: outcome.query,
                            apps: cached.apps,
                            failures: outcome.failures,
                            cached_at: Some(cached.observed_at_unix),
                        };
                    } else {
                        shell.catalog = Catalog::Failed {
                            query: outcome.query,
                            message: outcome
                                .failures
                                .iter()
                                .map(|failure| format!("{}: {}", failure.label, failure.message))
                                .collect::<Vec<_>>()
                                .join(" · "),
                        };
                    }
                } else {
                    shell.item_sizes = catalog::item_sizes(outcome.apps.len());
                    shell.list_scroll.scroll_to_item(0, ScrollStrategy::Top);
                    // Only a coherent, complete snapshot may replace the cache: a partial
                    // result would silently drop the offerings of the failed sources.
                    if outcome.failures.is_empty() && !outcome.apps.is_empty() {
                        shell
                            .cache
                            .record_search(&outcome.query, now_unix(), &outcome.apps);
                        shell.persist_cache(cx);
                    }
                    shell.catalog = Catalog::Ready {
                        query: outcome.query,
                        apps: outcome.apps,
                        failures: outcome.failures,
                        cached_at: None,
                    };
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
        if section == Section::Library && matches!(self.library, Library::Idle) {
            self.load_library(cx);
        }
        if section == Section::Updates {
            self.load_updates(cx);
        }
        if section == Section::Tasks && matches!(self.tasks, Tasks::Idle) {
            self.load_tasks(cx);
        }
        cx.notify();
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
                            details,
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

    fn close_details(&mut self, cx: &mut Context<Self>) {
        self.detail_generation += 1;
        self.detail = Detail::Closed;
        self.action = Action::None;
        cx.notify();
    }

    /// Shows the exact request and its consequences before anything runs.
    fn start_install(&mut self, cx: &mut Context<Self>) {
        let Detail::Ready { details, .. } = &self.detail else {
            return;
        };
        self.action = Action::Confirming {
            request: OperationRequest {
                kind: OperationKind::Install,
                target: details.package.clone(),
                version: None,
                scope: arca_core::InstallScope::Unknown,
            },
            offered_version: details.version.clone(),
        };
        cx.notify();
    }

    fn cancel_action(&mut self, cx: &mut Context<Self>) {
        self.action = Action::None;
        cx.notify();
    }

    /// Executes exactly one consented install off the UI thread.
    fn confirm_install(&mut self, cx: &mut Context<Self>) {
        let Action::Confirming { request, .. } = &self.action else {
            return;
        };
        let request = request.clone();
        self.action = Action::Running {
            request: request.clone(),
        };
        cx.notify();

        let task = cx.background_executor().spawn(async move {
            let provider =
                Source::for_kind(request.target.provider).map_err(|error| error.to_string())?;
            let consent = Consent::grant(&request);
            OperationService::new(provider)
                .execute(&request, &consent)
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            let _ = this.update(cx, |shell: &mut Shell, cx| {
                shell.action = Action::Finished { outcome };
                shell.library = Library::Idle;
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
        self.pass_note = Some("Running a dry maintenance pass…".to_owned());
        cx.notify();
        let task = cx.background_executor().spawn(async {
            let paths = PassPaths::discover().map_err(|error| error.to_string())?;
            let report =
                arca_runtime::run_pass_at(arca_runtime::WorkerOptions { dry_run: true }, &paths);
            Ok::<_, String>(match report.outcome {
                arca_runtime::PassOutcome::AlreadyRunning => {
                    "Another Arca process is already running a pass.".to_owned()
                }
                arca_runtime::PassOutcome::Disabled => {
                    "Automatic installation is off, so the pass recorded nothing.".to_owned()
                }
                arca_runtime::PassOutcome::Ran(rows) => format!(
                    "{} update(s) planned, {} executed (dry run).",
                    rows.len(),
                    report.executed.len()
                ),
                arca_runtime::PassOutcome::Failed(error) => format!("Pass failed: {error}"),
            })
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |shell: &mut Shell, cx| {
                shell.pass_note = Some(match result {
                    Ok(note) => note,
                    Err(error) => format!("Pass could not run: {error}"),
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
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async { catalog::installed() });
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            let _ = this.update(cx, |shell: &mut Shell, cx| {
                shell.library = match outcome {
                    Ok(instances) => {
                        shell.cache.record_inventory(now_unix(), &instances);
                        shell.persist_cache(cx);
                        Library::Ready {
                            instances,
                            cached_at: None,
                        }
                    }
                    Err(error) => match shell.cache.cached_inventory() {
                        Some(cached) => Library::Ready {
                            instances: cached.instances,
                            cached_at: Some(cached.observed_at_unix),
                        },
                        None => Library::Failed(error.to_string()),
                    },
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn set_dark(&mut self, dark: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.dark == dark {
            return;
        }
        self.dark = dark;
        let mode = if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        Theme::change(mode, None, cx);
        self.apply_surface_tint(window, cx);
        cx.notify();
    }

    fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_dark(!self.dark, window, cx);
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
                                .child("Arca"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child("Early preview"),
                        ),
                )
            });

        let browse = SidebarGroup::new("Browse").child(
            SidebarMenu::new().children(
                [Section::Discover, Section::Library, Section::Updates]
                    .map(|section| nav_item(section, self.section == section, cx)),
            ),
        );
        let manage = SidebarGroup::new("Manage").child(
            SidebarMenu::new().children(
                [Section::Tasks, Section::Settings]
                    .map(|section| nav_item(section, self.section == section, cx)),
            ),
        );

        let footer = v_flex().w_full().gap_3().when(!self.collapsed, |footer| {
            footer
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child("Dark theme"),
                        )
                        .child(Switch::new("dark-theme").checked(self.dark).on_change(
                            cx.listener(
                                |this: &mut Shell,
                                 checked: &bool,
                                 window: &mut Window,
                                 cx: &mut Context<Shell>| {
                                    this.set_dark(*checked, window, cx);
                                },
                            ),
                        )),
                )
                .child(
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child("Window material"),
                        )
                        .child(h_flex().gap_1().children(Material::ALL.map(|material| {
                            Button::new(format!("material-{}", material.key()))
                                    .label(material.label())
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
                        .child("WinGet installs · others read-only"),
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

    /// Writes the cache off the UI thread; failures leave the previous file intact.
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
        cx.notify();
        let task = cx.background_executor().spawn(async { catalog::updates() });
        cx.spawn(async move |this, cx| {
            let sources = task.await;
            let _ = this.update(cx, |shell: &mut Shell, cx| {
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
                shell.updates = if rows.is_empty() && !failures.is_empty() {
                    Updates::Failed(failures.join("; "))
                } else {
                    if !failures.is_empty() {
                        shell.cache_warning =
                            Some(format!("Update check incomplete: {}", failures.join("; ")));
                    }
                    Updates::Ready(rows)
                };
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
        // Re-evaluate rows against the new policy without another network round.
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
        cx.notify();
    }

    fn persist_preferences(&self, cx: &mut Context<Self>) {
        let Some(store) = self.preference_store.clone() else {
            return;
        };
        let preferences = self.preferences.clone();
        cx.background_executor()
            .spawn(async move {
                let _ = store.save(&preferences);
            })
            .detach();
    }

    fn set_advanced_mode(&mut self, advanced: bool, cx: &mut Context<Self>) {
        self.preferences.set_advanced(advanced);
        self.persist_preferences(cx);
        cx.notify();
    }

    /// Drops every cached search and inventory snapshot from memory and disk.
    fn clear_cache(&mut self, cx: &mut Context<Self>) {
        self.cache = CatalogCache::default();
        if let Some(store) = self.cache_store.clone() {
            let cache = self.cache.clone();
            cx.background_executor()
                .spawn(async move {
                    let _ = store.save(&cache);
                })
                .detach();
        }
        self.settings_note = Some("Offline cache cleared.".to_owned());
        cx.notify();
    }

    fn persist_cache(&self, cx: &mut Context<Self>) {
        let Some(store) = self.cache_store.clone() else {
            return;
        };
        let cache = self.cache.clone();
        cx.background_executor()
            .spawn(async move {
                let _ = store.save(&cache);
            })
            .detach();
    }

    fn status_line(&self) -> String {
        let source = match &self.health {
            Health::Probing => "checking sources…".to_owned(),
            Health::Known(statuses) => statuses
                .iter()
                .map(|status| match &status.health {
                    ProviderHealth::Ready {
                        version: Some(version),
                    } => format!("{} {version}", status.label),
                    ProviderHealth::Ready { version: None } => status.label.to_owned(),
                    ProviderHealth::Missing { .. } => format!("{} unavailable", status.label),
                    ProviderHealth::Broken { .. } => format!("{} broken", status.label),
                })
                .collect::<Vec<_>>()
                .join(" · "),
        };
        let body = match self.section {
            Section::Discover => match &self.catalog {
                Catalog::Idle => "Type a package name and press Enter.".to_owned(),
                Catalog::Loading { query } => format!("Searching \"{query}\"…"),
                Catalog::Ready {
                    query,
                    apps,
                    failures,
                    cached_at,
                } => {
                    if let Some(title) = &self.curated {
                        return format!(
                            "{source} · curated: {title} · {} packages · editorial selection, not a popularity ranking",
                            apps.len()
                        );
                    }
                    let unavailable = if failures.is_empty() {
                        String::new()
                    } else {
                        format!(" · {} source(s) failed", failures.len())
                    };
                    let cached = cached_at.map_or_else(String::new, |observed| {
                        format!(" · offline: observed {}", cache_age(now_unix(), observed))
                    });
                    format!(
                        "{} results for \"{query}\"{unavailable}{cached}",
                        apps.len()
                    )
                }
                Catalog::Failed { query, message } => {
                    format!("Search for \"{query}\" failed: {message}")
                }
            },
            Section::Library => match &self.library {
                Library::Idle | Library::Loading => "Reading installed software…".to_owned(),
                Library::Ready {
                    instances,
                    cached_at,
                } => {
                    let cached = cached_at.map_or_else(String::new, |observed| {
                        format!(" · offline: observed {}", cache_age(now_unix(), observed))
                    });
                    format!(
                        "{} WinGet-attributed installations{cached}",
                        instances.len()
                    )
                }
                Library::Failed(message) => format!("Inventory failed: {message}"),
            },
            Section::Updates => match &self.updates {
                Updates::Idle | Updates::Loading => {
                    "Checking installed software for updates…".to_owned()
                }
                Updates::Ready(rows) => {
                    let policy = self.preferences.update_policy();
                    let automatic = if policy.automatic_install() {
                        let window = policy.window();
                        format!(
                            "automatic installation on · {:02}:{:02}–{:02}:{:02}",
                            window.start_minute() / 60,
                            window.start_minute() % 60,
                            window.end_minute() / 60,
                            window.end_minute() % 60
                        )
                    } else {
                        "automatic installation off".to_owned()
                    };
                    format!("{} updates reported · {automatic}", rows.len())
                }
                Updates::Failed(message) => format!("Update check failed: {message}"),
            },
            Section::Tasks => {
                let records = match &self.tasks {
                    Tasks::Idle | Tasks::Loading => "Reading maintenance records…".to_owned(),
                    Tasks::Ready(records) => format!("{} recorded decision(s)", records.len()),
                    Tasks::Failed(message) => format!("Task records unavailable: {message}"),
                };
                let action = match &self.action {
                    Action::None => "No operation has run in this session.".to_owned(),
                    Action::Confirming { request, .. } => {
                        format!("Waiting for confirmation: {}", request.target.id)
                    }
                    Action::Running { request } => {
                        format!("Running {} on {}", request.kind.as_str(), request.target.id)
                    }
                    Action::Finished { outcome } => match outcome {
                        Ok(job) => format!(
                            "{} {}: {}",
                            job.request.kind.as_str(),
                            job.request.target.id,
                            job.state.as_str()
                        ),
                        Err(message) => format!("Operation did not run: {message}"),
                    },
                };
                format!("{records} · {action}")
            }
            Section::Settings => match &self.preference_warning {
                Some(_) => "Preferences could not be loaded; factory priority is shown.".to_owned(),
                None => {
                    "Source priority applies to new installs and saves automatically.".to_owned()
                }
            },
        };
        format!("{source} · {body}")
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
                                    .accessibility_label("Toggle sidebar")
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
                                    .child(section.label()),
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
                                    .tooltip(if self.dark {
                                        "Switch to light theme"
                                    } else {
                                        "Switch to dark theme"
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
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let package = &app.refs()[0];
        let version = app.version().unwrap_or("version unknown");
        let detail = if advanced {
            let origin = if package.provider.as_str() == package.source.as_str() {
                package.source.as_str().to_owned()
            } else {
                format!(
                    "{} via {}",
                    package.source,
                    provider_label(package.provider)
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
        let apps: Vec<CatalogApp> = collection
            .packages()
            .iter()
            .filter_map(|package| {
                CatalogApp::new(package.name().to_owned(), vec![package.package().clone()]).ok()
            })
            .collect();
        if apps.is_empty() {
            return;
        }
        self.curated = Some(collection.title().to_owned());
        self.generation += 1;
        self.detail = Detail::Closed;
        self.detail_generation += 1;
        self.item_sizes = catalog::item_sizes(apps.len());
        self.list_scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.catalog = Catalog::Ready {
            query: collection.title().to_owned(),
            apps,
            failures: Vec::new(),
            cached_at: None,
        };
        cx.notify();
    }

    fn render_collections(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        if self.collections.is_empty() {
            return empty_pane(
                theme,
                "Search WinGet community, Microsoft Store and Scoop. Results are read-only observations; nothing is installed.",
            );
        }
        let mut content = v_flex()
            .gap_3()
            .p_6()
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Curated collections"),
            )
            .child(
                div()
                    .max_w(px(640.))
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(
                        "Editorial selections that reference exact, verified package ids. They are not popularity rankings.",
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
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(collection.title().to_owned()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(format!("{} package(s)", collection.packages().len())),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(collection.description().to_owned()),
                    ),
            );
        }
        content.into_any_element()
    }

    fn render_library(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        match &self.library {
            Library::Idle | Library::Loading => {
                empty_pane(theme, "Reading installed software from WinGet…")
            }
            Library::Failed(message) => empty_pane(
                theme,
                format!("Could not read installed software: {message}"),
            ),
            Library::Ready { instances, .. } if instances.is_empty() => empty_pane(
                theme,
                "WinGet did not report any installations it attributes to its community source.",
            ),
            Library::Ready { instances, .. } => v_flex()
                .id("library-list")
                .size_full()
                .overflow_y_scroll()
                .children(instances.iter().enumerate().map(|(index, instance)| {
                    let ownership = match instance.ownership {
                        Ownership::Observed { provider } => {
                            format!("observed by {provider}")
                        }
                        Ownership::Unknown => "ownership unknown".to_owned(),
                    };
                    let scope = match instance.scope {
                        InstallScope::User => "user scope",
                        InstallScope::Machine => "machine scope",
                        InstallScope::Unknown => "scope unknown",
                    };
                    h_flex()
                        .w_full()
                        .h(px(catalog::ROW_HEIGHT))
                        .px(px(24.))
                        .gap_3()
                        .items_center()
                        .border_b_1()
                        .border_color(theme.border.opacity(0.6))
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
                                        .child(instance.package.id.as_str().to_owned()),
                                )
                                .child(div().text_xs().text_color(theme.muted_foreground).child(
                                    format!(
                                        "{} · {} · {scope} · {ownership}",
                                        instance.installed_version, instance.package.source
                                    ),
                                )),
                        )
                        .child(div().flex_1())
                        .child({
                            let target = UpdateTarget::of(instance);
                            let excluded = self.preferences.update_policy().is_excluded(&target);
                            Button::new(format!("exclude-{index}"))
                                .ghost()
                                .small()
                                .label(if excluded { "Include" } else { "Exclude" })
                                .on_click(cx.listener(
                                    move |this: &mut Shell,
                                          _: &ClickEvent,
                                          _: &mut Window,
                                          cx: &mut Context<Shell>| {
                                        this.toggle_exclusion(target.clone(), cx);
                                    },
                                ))
                        })
                }))
                .into_any_element(),
        }
    }

    fn render_updates(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let rows = match &self.updates {
            Updates::Idle | Updates::Loading => {
                return empty_pane(theme, "Checking installed software for updates…");
            }
            Updates::Failed(message) => {
                return empty_pane(theme, format!("Updates are unavailable: {message}"));
            }
            Updates::Ready(rows) => rows,
        };
        if rows.is_empty() {
            return empty_pane(
                theme,
                "No source reported an update. Automatic installation stays off until you turn it on.",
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
                    .label("Check again")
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
                    .label("Dry maintenance pass")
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
        for row in rows {
            let update = &row.update;
            let decision = match &row.decision {
                Decision::Allowed { from, to, .. } => {
                    format!("ready to update automatically from {from} to {to}")
                }
                Decision::Skipped { reason, .. } => reason.message().to_owned(),
            };
            list = list.child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .child(update.instance.package.id.as_str().to_owned()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!(
                                "{} → {} · {}",
                                update.instance.installed_version,
                                update.available_version,
                                update.instance.package.source
                            )),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(decision),
                    ),
            );
        }
        list.into_any_element()
    }

    fn render_tasks(&self, theme: &Theme) -> AnyElement {
        let mut content = v_flex().gap_3();
        match &self.tasks {
            Tasks::Idle | Tasks::Loading => {
                content = content.child(empty_pane(theme, "Reading maintenance records…"));
            }
            Tasks::Failed(message) => {
                content = content.child(empty_pane(
                    theme,
                    format!("Task records are unavailable: {message}"),
                ));
            }
            Tasks::Ready(records) if records.is_empty() => {
                content = content.child(empty_pane(
                    theme,
                    "No maintenance decision has been recorded yet. The updater writes one record per evaluated update.",
                ));
            }
            Tasks::Ready(records) => {
                let mut list = v_flex().id("tasks-list").gap_2().overflow_y_scroll();
                for record in records {
                    let version = record.version.clone().unwrap_or_else(|| "—".to_owned());
                    let message = record.message.clone().unwrap_or_default();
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
                                            .child(record.package.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(format!("{} · {version}", record.provider)),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(if record.state == "failed" {
                                        theme.danger
                                    } else {
                                        theme.muted_foreground
                                    })
                                    .child(if message.is_empty() {
                                        record.state.clone()
                                    } else {
                                        format!("{} · {message}", record.state)
                                    }),
                            ),
                    );
                }
                content = content.child(list);
            }
        }

        let session = match &self.action {
            Action::None => None,
            Action::Confirming { request, .. } => Some(format!(
                "Waiting for confirmation: {} {}.",
                request.kind.as_str(),
                request.target.id
            )),
            Action::Running { request } => Some(format!(
                "Running {} on {}. WinGet cannot report reliable progress.",
                request.kind.as_str(),
                request.target.id
            )),
            Action::Finished { outcome: Ok(job) } => Some(format!(
                "{} {}: {}{}",
                job.request.kind.as_str(),
                job.request.target.id,
                job.state.as_str(),
                job.message
                    .as_ref()
                    .map(|message| format!(" · {message}"))
                    .unwrap_or_default()
            )),
            Action::Finished {
                outcome: Err(error),
            } => Some(format!("The operation did not run: {error}")),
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
                                "The requested source is not offered for this app."
                            }
                            ChoiceReason::OverrideUnavailable => {
                                "This app's preferred source is no longer offered."
                            }
                            ChoiceReason::NoEligibleSource => {
                                "No offering belongs to a source in your priority list."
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
                                            .child(provider_label(package.provider)),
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
                                    .label("Choose")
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
                        .child("Loading source details…"),
                )
                .into_any_element(),
            Detail::Failed { message } => v_flex()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.danger)
                        .child("Details are unavailable."),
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
                        "Source",
                        details.package.source.to_string(),
                    ))
                    .child(meta_line(
                        theme,
                        "Package id",
                        details.package.id.as_str().to_owned(),
                    ))
                    .child(meta_line(
                        theme,
                        "Version",
                        details
                            .version
                            .clone()
                            .unwrap_or_else(|| "not reported by the source".to_owned()),
                    ));

                if self.preferences.advanced() {
                    content = content.child(meta_line(
                        theme,
                        "Provider",
                        provider_label(details.package.provider).to_owned(),
                    ));
                }
                if let Some(publisher) = &details.publisher {
                    content = content.child(meta_line(theme, "Publisher", publisher.clone()));
                }
                if let Some(license) = &details.license {
                    content = content.child(meta_line(theme, "License", license.clone()));
                }
                if let Some(homepage) = &details.homepage {
                    content = content.child(meta_line(theme, "Homepage", homepage.clone()));
                }
                if let Some(description) = &details.description {
                    content = content.child(meta_line(theme, "Description", description.clone()));
                }

                let key = self.override_key(&details.package);
                let preferred = self.preferences.per_app_override(&key).cloned();
                let package = details.package.clone();
                let prefer_package = package.clone();
                content = content.child(meta_line(
                    theme,
                    "Preferred source",
                    preferred
                        .as_ref()
                        .map(|choice| choice.source().as_str().to_owned())
                        .unwrap_or_else(|| "follows the global priority".to_owned()),
                ));
                let mut preference_row = h_flex().gap_2().child(
                    Button::new("prefer-source")
                        .ghost()
                        .small()
                        .label("Always use this source")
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
                            .label("Clear")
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
                content
                    .child(preference_row)
                    .child(self.render_detail_action(theme, capabilities, details, cx))
                    .into_any_element()
            }
        };

        v_flex()
            .id("detail-panel")
            .w(px(380.))
            .h_full()
            .flex_shrink_0()
            .gap_3()
            .p(px(20.))
            .overflow_y_scroll()
            .border_l_1()
            .border_color(theme.border.opacity(0.7))
            .bg(theme.sidebar.opacity(0.45))
            .child(
                h_flex().w_full().justify_end().child(
                    Button::new("close-detail")
                        .ghost()
                        .small()
                        .label("Close")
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
            .child(body)
            .into_any_element()
    }

    /// Consent and job state for the selected offering.
    ///
    /// A mutation is only reachable through an explicit confirmation of the
    /// exact source-qualified identity shown above it.
    fn render_detail_action(
        &self,
        theme: &Theme,
        capabilities: &ProviderCapabilities,
        details: &CatalogDetails,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match &self.action {
            Action::None => {
                if capabilities.install {
                    v_flex()
                        .gap_2()
                        .child(
                            Button::new("start-install")
                                .primary()
                                .label("Install…")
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
                                .child(format!(
                                    "Runs winget install for {} in {}. You will see the exact command and agreements first.",
                                    details.package.id, details.package.source
                                )),
                        )
                        .into_any_element()
                } else {
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("This source is read-only in this build; no install action is offered.")
                        .into_any_element()
                }
            }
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
                        .child(format!("Install {}?", request.target.id)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!(
                            "Source {} · {}",
                            request.target.source,
                            offered_version
                                .as_deref()
                                .map(|version| format!("offers {version}"))
                                .unwrap_or_else(|| "version not reported".to_owned())
                        )),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(
                            "Arca will run winget with --accept-package-agreements --accept-source-agreements. This changes software on this device; the source's own checks still apply.",
                        ),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("confirm-install")
                                .primary()
                                .small()
                                .label("Confirm install")
                                .on_click(cx.listener(
                                    |this: &mut Shell,
                                     _: &ClickEvent,
                                     _: &mut Window,
                                     cx: &mut Context<Shell>| {
                                        this.confirm_install(cx);
                                    },
                                )),
                        )
                        .child(
                            Button::new("cancel-install")
                                .ghost()
                                .small()
                                .label("Cancel")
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
            Action::Running { request } => v_flex()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .child(format!("Installing {}…", request.target.id)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("WinGet does not report reliable progress here; the result is reconciled against installed state when it finishes."),
                )
                .into_any_element(),
            Action::Finished { outcome } => {
                let (title, message) = match outcome {
                    Ok(job) => (
                        match job.state {
                            arca_core::JobState::Succeeded => "Operation succeeded",
                            arca_core::JobState::Failed => "Operation failed",
                            arca_core::JobState::Canceled => "Operation canceled",
                            _ => "Operation finished",
                        },
                        job.message.clone().unwrap_or_default(),
                    ),
                    Err(error) => ("Operation did not run", error.clone()),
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
                            .label("Done")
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
            }
        }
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
                            .child("Install source priority"),
                    )
                    .child(
                        div()
                            .max_w(px(640.))
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(
                                "Arca installs from the first eligible source below. Updates and \
                                 uninstalls always use the source that owns the installation.",
                            ),
                    );
                for (index, source) in priority.iter().enumerate() {
                    panel = panel.child(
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
                                    .child(div().text_sm().child(provider_label(source.provider())))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(source.source().to_string()),
                                    ),
                            )
                            .child(
                                Button::new(format!("priority-up-{index}"))
                                    .ghost()
                                    .small()
                                    .label("Up")
                                    .on_click(cx.listener(
                                        move |this: &mut Shell,
                                              _: &ClickEvent,
                                              _: &mut Window,
                                              cx: &mut Context<Shell>| {
                                            this.move_source_priority(index, -1, cx);
                                        },
                                    )),
                            )
                            .child(
                                Button::new(format!("priority-down-{index}"))
                                    .ghost()
                                    .small()
                                    .label("Down")
                                    .on_click(cx.listener(
                                        move |this: &mut Shell,
                                              _: &ClickEvent,
                                              _: &mut Window,
                                              cx: &mut Context<Shell>| {
                                            this.move_source_priority(index, 1, cx);
                                        },
                                    )),
                            ),
                    );
                }
                let policy = self.preferences.update_policy();
                let window = policy.window();
                panel = panel.child(
                    div()
                        .pt_4()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Automatic updates"),
                );
                panel = panel.child(
                    div()
                        .max_w(px(640.))
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(
                            "Automatic installation is off until you turn it on. Arca only \
                             updates software it observed a manager owning, inside the \
                             maintenance window, and skips anything needing a prompt, new \
                             terms or a running app.",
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
                                    "Automatic installation: On"
                                } else {
                                    "Automatic installation: Off"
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
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(format!(
                                    "Window {:02}:{:02}–{:02}:{:02} · {} exact exclusions",
                                    window.start_minute() / 60,
                                    window.start_minute() % 60,
                                    window.end_minute() / 60,
                                    window.end_minute() % 60,
                                    policy.exclusions().count()
                                )),
                        ),
                );
                panel = panel.child(
                    div()
                        .max_w(px(640.))
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(
                            "Tray and Task Scheduler modes arrive with the updater \
                             milestone; nothing runs while Arca is closed in this build.",
                        ),
                );
                panel = panel.child(
                    div()
                        .pt_4()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Package managers"),
                );
                panel = panel.child(
                    div()
                        .max_w(px(640.))
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(
                            "Arca uses the managers already installed on this device. It \
                             never installs or repairs one silently: the official steps \
                             below are yours to run.",
                        ),
                );
                let statuses: Vec<(String, String, String)> = match &self.health {
                    Health::Probing => vec![("Checking…".to_owned(), String::new(), String::new())],
                    Health::Known(statuses) => statuses
                        .iter()
                        .map(|status| {
                            let (state, setup) = match &status.health {
                                ProviderHealth::Ready {
                                    version: Some(version),
                                } => (format!("Ready · {version}"), String::new()),
                                ProviderHealth::Ready { version: None } => {
                                    ("Ready · version not reported".to_owned(), String::new())
                                }
                                ProviderHealth::Missing { guidance } => (
                                    "Missing".to_owned(),
                                    format!("{guidance} {}", official_setup(status.label)),
                                ),
                                ProviderHealth::Broken { reason } => (
                                    "Broken".to_owned(),
                                    format!("{reason} {}", official_setup(status.label)),
                                ),
                            };
                            (status.label.to_owned(), state, setup)
                        })
                        .collect(),
                };
                for (label, state, setup) in statuses {
                    let mut row = v_flex().max_w(px(640.)).gap_1().child(
                        h_flex().gap_3().child(div().text_sm().child(label)).child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(state),
                        ),
                    );
                    if !setup.is_empty() {
                        row = row.child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(setup),
                        );
                    }
                    panel = panel.child(row);
                }
                panel = panel.child(
                    Button::new("reprobe-sources")
                        .ghost()
                        .small()
                        .label("Check again")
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
                        .child("Interface"),
                );
                panel = panel.child(
                    h_flex()
                        .max_w(px(640.))
                        .gap_3()
                        .items_center()
                        .child(div().text_sm().child(
                            "Advanced mode — show package ids, providers and exact identity",
                        ))
                        .child(
                            Switch::new("advanced-mode")
                                .checked(self.preferences.advanced())
                                .on_change(cx.listener(
                                    |this: &mut Shell,
                                     checked: &bool,
                                     _: &mut Window,
                                     cx: &mut Context<Shell>| {
                                        this.set_advanced_mode(*checked, cx);
                                    },
                                )),
                        ),
                );
                panel = panel.child(
                    div()
                        .pt_4()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Offline data"),
                );
                panel = panel.child(
                    h_flex()
                        .max_w(px(640.))
                        .gap_3()
                        .items_center()
                        .child(div().text_sm().child(format!(
                            "{} cached search(es) · inventory {}",
                            self.cache.search_count(),
                            if self.cache.cached_inventory().is_some() {
                                "cached"
                            } else {
                                "not cached"
                            }
                        )))
                        .child(
                            Button::new("clear-cache")
                                .ghost()
                                .small()
                                .label("Clear cache")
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
                        .max_w(px(640.))
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!(
                            "Saved to {}. Source priority and the automatic-update policy save immediately.",
                            self.preference_store
                                .as_ref()
                                .map(|store| store.path().display().to_string())
                                .unwrap_or_else(
                                    || "no user profile (changes last one session)".into()
                                )
                        )),
                );
                if let Some(warning) = &self.preference_warning {
                    panel = panel.child(
                        div()
                            .max_w(px(640.))
                            .text_xs()
                            .text_color(theme.warning)
                            .child(format!("Preferences were not loaded: {warning}")),
                    );
                }
                if let Some(warning) = &self.cache_warning {
                    panel = panel.child(
                        div()
                            .max_w(px(640.))
                            .text_xs()
                            .text_color(theme.warning)
                            .child(format!("Offline results are unavailable: {warning}")),
                    );
                }
                return panel.into_any_element();
            }
            Section::Discover => {}
        }

        match &self.catalog {
            Catalog::Ready { apps, .. } if !apps.is_empty() => {
                let item_sizes = self.item_sizes.clone();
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
                        range
                            .map(|index| {
                                Shell::row_element(&apps[index], index, advanced, &theme, cx)
                                    .into_any_element()
                            })
                            .collect::<Vec<AnyElement>>()
                    },
                )
                .track_scroll(&self.list_scroll)
                .into_any_element()
            }
            Catalog::Ready { query, .. } => {
                empty_pane(theme, format!("No packages matched \"{query}\"."))
            }
            Catalog::Loading { query } => empty_pane(theme, format!("Searching \"{query}\"…")),
            Catalog::Failed { message, .. } => empty_pane(theme, message.clone()),
            Catalog::Idle => self.render_collections(theme, cx),
        }
    }
}

/// Official, documented recovery path for one package manager.
fn official_setup(label: &str) -> &'static str {
    match label {
        "WinGet" | "Store" => "Install App Installer from Microsoft Store (product 9NBLGGH4NNS1).",
        "Scoop" => {
            "Official per-user setup: Set-ExecutionPolicy RemoteSigned -Scope CurrentUser; \
             irm get.scoop.sh | iex"
        }
        _ => "",
    }
}

/// Human-readable name of a package source provider.
fn provider_label(provider: ProviderKind) -> &'static str {
    match provider {
        ProviderKind::Winget => "WinGet community",
        ProviderKind::MsStore => "Microsoft Store",
        ProviderKind::Scoop => "Scoop",
    }
}

/// A labelled detail field: muted caption above its value.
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

fn cache_age(now: u64, observed: u64) -> String {
    let seconds = now.saturating_sub(observed);
    match seconds {
        0..=59 => "just now".to_owned(),
        60..=3_599 => format!("{} min ago", seconds / 60),
        3_600..=86_399 => format!("{} h ago", seconds / 3_600),
        _ => format!("{} d ago", seconds / 86_400),
    }
}

/// A muted, centered message for an empty or pending pane.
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
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let sidebar = self.render_sidebar(&theme, cx);
        let header = self.render_header(&theme, cx);
        let list = self.render_list(&theme, cx);

        let main = v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(
                v_flex()
                    .w_full()
                    .px(px(24.))
                    .pt(px(20.))
                    .pb(px(12.))
                    .gap_2()
                    .child(header),
            )
            .child(div().flex_1().min_h_0().w_full().child(list));

        let detail = self.render_detail(&theme, cx);
        let has_detail = !matches!(self.detail, Detail::Closed);

        h_flex()
            .id("shell-root")
            .size_full()
            .text_color(theme.foreground)
            .child(sidebar)
            .child(main)
            .when(has_detail, |row| row.child(detail))
    }
}
