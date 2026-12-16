//! Simple shell: sidebar navigation, search input, virtualized results, theme
//! switching and window material selection.
//!
//! Search runs the read-only WinGet adapter off the UI thread. Rows are real
//! community-source results; this shell never installs, updates or removes
//! anything.

use std::ops::Range;
use std::rc::Rc;

use arca_core::{CatalogApp, ProviderHealth};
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
                this.section = section;
                cx.notify();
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
    },
    Failed {
        query: String,
        message: String,
    },
}

/// Source health, as last observed off the UI thread.
enum Health {
    Probing,
    Known(ProviderHealth),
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
    /// Incremented per submitted search; completions for older queries are dropped.
    generation: u64,
    item_sizes: Rc<Vec<Size<Pixels>>>,
    list_scroll: VirtualListScrollHandle,
}

impl Shell {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search WinGet community packages, then press Enter")
        });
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

        let mut shell = Self {
            section: Section::Discover,
            collapsed: false,
            dark: false,
            material: Material::Solid,
            search,
            _search_subscription: subscription,
            catalog: Catalog::Idle,
            health: Health::Probing,
            generation: 0,
            item_sizes: catalog::item_sizes(0),
            list_scroll: VirtualListScrollHandle::new(),
        };
        shell.probe_source(cx);
        shell
    }

    /// Probes the source CLI once, off the UI thread.
    fn probe_source(&mut self, cx: &mut Context<Self>) {
        let task = cx.background_executor().spawn(async { catalog::probe() });
        cx.spawn(async move |this, cx| {
            let health = task.await;
            let _ = this.update(cx, |shell: &mut Shell, cx| {
                shell.health = match health {
                    Ok(health) => Health::Known(health),
                    Err(error) => Health::Failed(error.to_string()),
                };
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
        self.generation += 1;
        let generation = self.generation;
        self.catalog = Catalog::Loading {
            query: query.clone(),
        };
        self.item_sizes = catalog::item_sizes(0);
        cx.notify();

        let task = cx
            .background_executor()
            .spawn(async move { catalog::search(query) });
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            let _ = this.update(cx, |shell: &mut Shell, cx| {
                if shell.generation != generation {
                    return;
                }
                shell.catalog = match outcome.result {
                    Ok(apps) => {
                        shell.item_sizes = catalog::item_sizes(apps.len());
                        shell.list_scroll.scroll_to_item(0, ScrollStrategy::Top);
                        Catalog::Ready {
                            query: outcome.query,
                            apps,
                        }
                    }
                    Err(error) => Catalog::Failed {
                        query: outcome.query,
                        message: error.to_string(),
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
                        .child("WinGet community source · installs not exposed yet"),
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

    fn status_line(&self) -> String {
        let source = match &self.health {
            Health::Probing => "checking winget…".to_owned(),
            Health::Known(ProviderHealth::Ready {
                version: Some(version),
            }) => {
                format!("winget {version} · read-only community source")
            }
            Health::Known(ProviderHealth::Ready { version: None }) => {
                "winget ready · read-only community source".to_owned()
            }
            Health::Known(ProviderHealth::Missing { guidance }) => guidance.clone(),
            Health::Known(ProviderHealth::Broken { reason }) => {
                format!("winget is not usable: {reason}")
            }
            Health::Failed(error) => format!("winget probe failed: {error}"),
        };
        let catalog = match &self.catalog {
            Catalog::Idle => "Type a package name and press Enter.".to_owned(),
            Catalog::Loading { query } => format!("Searching \"{query}\"…"),
            Catalog::Ready { query, apps } => format!("{} results for \"{query}\"", apps.len()),
            Catalog::Failed { query, message } => {
                format!("Search for \"{query}\" failed: {message}")
            }
        };
        format!("{source} · {catalog}")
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

    fn row_element(app: &CatalogApp, theme: &Theme) -> impl IntoElement + use<> {
        let package = &app.refs()[0];
        let version = app.version().unwrap_or("version unknown");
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
                            .child(app.display_name().to_owned()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!("{} · {version} · {}", package.id, package.source)),
                    ),
            )
    }

    fn render_list(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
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
                        range
                            .map(|index| {
                                Shell::row_element(&apps[index], cx.theme()).into_any_element()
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
            Catalog::Idle => empty_pane(
                theme,
                "Search the WinGet community source. Results come from winget; nothing is installed.",
            ),
        }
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
                .text_sm()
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

        h_flex()
            .id("shell-root")
            .size_full()
            .text_color(theme.foreground)
            .child(sidebar)
            .child(main)
    }
}
