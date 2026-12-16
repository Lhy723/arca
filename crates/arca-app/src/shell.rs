//! M0 feasibility shell: sidebar navigation, search input, virtualized list,
//! theme switching and window material selection.
//!
//! Every list row is synthetic fixture data (see `fixture.rs`); nothing here
//! talks to a package manager or represents a real catalog.

use std::ops::Range;
use std::rc::Rc;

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

use crate::fixture::{self, FixtureRow};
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

pub(crate) struct Shell {
    section: Section,
    collapsed: bool,
    dark: bool,
    material: Material,
    search: Entity<InputState>,
    _search_subscription: Subscription,
    /// Lowercased filter text currently applied to `visible`.
    query: String,
    rows: Vec<FixtureRow>,
    /// Indices into `rows` that match `query`, in display order.
    visible: Vec<usize>,
    item_sizes: Rc<Vec<Size<Pixels>>>,
    list_scroll: VirtualListScrollHandle,
}

impl Shell {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Filter synthetic rows"));
        let subscription = cx.subscribe(
            &search,
            |this: &mut Shell,
             _: Entity<InputState>,
             event: &InputEvent,
             cx: &mut Context<Shell>| {
                if matches!(event, InputEvent::Change) {
                    this.apply_filter(cx);
                    cx.notify();
                }
            },
        );

        let rows = fixture::rows();
        let visible: Vec<usize> = (0..rows.len()).collect();
        let item_sizes = fixture::item_sizes(visible.len());

        Self {
            section: Section::Discover,
            collapsed: false,
            dark: false,
            material: Material::Solid,
            search,
            _search_subscription: subscription,
            query: String::new(),
            rows,
            visible,
            item_sizes,
            list_scroll: VirtualListScrollHandle::new(),
        }
    }

    fn apply_filter(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value().trim().to_lowercase();
        if query == self.query {
            return;
        }
        self.query = query;
        self.visible = fixture::filter_indices(&self.rows, &self.query);
        self.item_sizes = fixture::item_sizes(self.visible.len());
        if !self.visible.is_empty() {
            self.list_scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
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
                                .child("M0 feasibility"),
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
                        .child("M0 feasibility shell · synthetic rows only"),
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

    fn render_header(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let section = self.section;
        let status = if self.query.is_empty() {
            format!(
                "{} synthetic fixture rows · not catalog data",
                self.rows.len()
            )
        } else {
            format!(
                "{} of {} synthetic fixture rows match the filter",
                self.visible.len(),
                self.rows.len()
            )
        };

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

    fn row_element(row: &FixtureRow, theme: &Theme) -> impl IntoElement + use<> {
        h_flex()
            .w_full()
            .h(px(fixture::ROW_HEIGHT))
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
                            .child(row.title.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(row.detail.clone()),
                    ),
            )
    }

    fn render_list(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let item_sizes = self.item_sizes.clone();
        v_virtual_list(
            cx.entity(),
            "fixture-list",
            item_sizes,
            |this: &mut Shell, range: Range<usize>, _: &mut Window, cx: &mut Context<Shell>| {
                range
                    .map(|index| {
                        let row = &this.rows[this.visible[index]];
                        Shell::row_element(row, cx.theme()).into_any_element()
                    })
                    .collect::<Vec<AnyElement>>()
            },
        )
        .track_scroll(&self.list_scroll)
    }
}

impl Render for Shell {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let sidebar = self.render_sidebar(&theme, cx);
        let header = self.render_header(&theme, cx);
        let list = self.render_list(cx);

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
