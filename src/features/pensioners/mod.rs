mod detail;
mod editor;
pub mod enrollment;
pub mod global_search;
pub mod model;
mod table;

use gpui_kit::{
    component::{
        Icon, IconName, IndexPath, Sizable as _, StyledExt as _, h_flex,
        input::{Input, InputEvent, InputState},
        label::Label,
        select::{SelectEvent, SelectState},
        table::{DataTable, TableState},
        v_flex,
    },
    prelude::FluentBuilder as _,
    *,
};

use crate::{
    components::{
        button::AppButton,
        loading,
        status_badge::{StatusBadge, StatusTone},
    },
    state::{
        session::SessionState,
        store::{ComedorStore, DataLoad},
    },
    theme::{ActiveDylanTheme as _, Radii, Spacing, Typography},
};

use self::{
    detail::{DetailTab, DetailTables, MonthChoice},
    model::{Pensioner, PensionerFilter, PensionerId, search_pensioners},
    table::PensionersTable,
};

/// Origen de la selección actual del pensionista (buscador global, listado o huella).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionSource {
    GlobalSearch,
    ManualSearch,
    BiometricMatch,
}

impl SelectionSource {
    pub const fn label(self) -> &'static str {
        match self {
            Self::GlobalSearch => "Buscador global",
            Self::ManualSearch => "Listado Pensionistas",
            Self::BiometricMatch => "Huella",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectedPensioner {
    pub id: PensionerId,
    pub source: SelectionSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PensionersEvent {
    Selected(PensionerId),
    Cleared,
    OpenEnrollment(PensionerId),
}

pub struct PensionersView {
    focus: FocusHandle,
    store: Entity<ComedorStore>,
    session: Entity<SessionState>,
    search_input: Entity<InputState>,
    table: Entity<TableState<PensionersTable>>,
    detail_tables: DetailTables,
    detail_tab: DetailTab,
    detail_month: MonthChoice,
    detail_month_select: Entity<SelectState<Vec<MonthChoice>>>,
    filter: PensionerFilter,
    selected: Option<SelectedPensioner>,
    _subscriptions: [Subscription; 4],
}

impl EventEmitter<PensionersEvent> for PensionersView {}

impl PensionersView {
    pub fn new(
        store: Entity<ComedorStore>,
        session: Entity<SessionState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        let search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Buscar por nombre, DNI, código o celular…")
        });
        let rows = store.read(cx).ledger().pensioners().to_vec();
        let owner = cx.weak_entity();
        let table = cx.new(|cx| {
            TableState::new(PensionersTable::new(owner, rows), window, cx)
                .col_movable(false)
                .row_selectable(false)
                .col_selectable(false)
                .cell_selectable(false)
        });

        let detail_tables = DetailTables::new(window, cx);
        let detail_month = MonthChoice::current();
        let detail_month_select = cx.new(|cx| {
            SelectState::new(
                MonthChoice::recent_months(detail_month),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
        });

        let observe_store = cx.observe(&store, |view, _, cx| view.sync_table(cx));
        let observe_session = cx.observe(&session, |view, _, cx| view.sync_table(cx));
        let subscription = cx.subscribe(&search_input, |view, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                view.sync_table(cx);
            }
        });
        let month_subscription = cx.subscribe(&detail_month_select, |view, _, event, cx| {
            if let SelectEvent::Confirm(Some(choice)) = event {
                if view.detail_month != *choice {
                    view.detail_month = *choice;
                    view.sync_detail_tables(cx);
                    cx.notify();
                }
            }
        });

        Self {
            focus,
            store,
            session,
            search_input,
            table,
            detail_tables,
            detail_tab: DetailTab::Consumptions,
            detail_month,
            detail_month_select,
            filter: PensionerFilter::All,
            selected: None,
            _subscriptions: [
                observe_store,
                observe_session,
                subscription,
                month_subscription,
            ],
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    pub fn set_selected(&mut self, selected: Option<SelectedPensioner>, cx: &mut Context<Self>) {
        if self.selected != selected {
            self.selected = selected;
            self.detail_tab = DetailTab::Consumptions;
            self.sync_detail_tables(cx);
            cx.notify();
        }
    }

    pub fn load_data(&self, force: bool, cx: &mut Context<Self>) {
        self.store.update(cx, |store, cx| {
            if let Some(selected) = self
                .selected
                .filter(|selected| store.ledger().find_pensioner(selected.id).is_some())
            {
                store.load_pensioner_history(selected.id, force, cx);
            } else {
                store.load_pensioners(force, cx);
            }
        });
    }

    pub fn reset_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_filters(window, cx);
        self.table.update(cx, |table, cx| {
            table.delegate_mut().hide_balances();
            cx.notify();
        });
    }

    fn clear_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.filter = PensionerFilter::All;
        self.search_input
            .update(cx, |input, cx| input.clean(window, cx));
        self.sync_table(cx);
    }

    fn sync_table(&mut self, cx: &mut Context<Self>) {
        let ledger = self.store.read(cx).ledger();
        let query = self.search_input.read(cx).value();
        let rows = search_pensioners(ledger.pensioners(), query.as_ref(), self.filter)
            .into_iter()
            .cloned()
            .collect();
        let permissions = self.session.read(cx).pensioner_permissions();
        self.table.update(cx, |table, cx| {
            table.delegate_mut().set_rows(rows, permissions);
            cx.notify();
        });
        self.sync_detail_tables(cx);
        cx.notify();
    }

    fn render_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.dylan_theme().palette;
        let count = self.table.read(cx).delegate().len();
        let store = self.store.read(cx);
        let catalog = store.ledger().pensioners();
        let total = catalog.len();
        let active_count = catalog.iter().filter(|p| p.active).count();
        let inactive_count = total.saturating_sub(active_count);
        let enrolled_count = catalog.iter().filter(|p| p.fingerprint_enrolled).count();
        let load = store.pensioners_load();
        let permissions = self.session.read(cx).pensioner_permissions();
        let filtered = self.filter != PensionerFilter::All
            || !self.search_input.read(cx).value().trim().is_empty();

        let filter_count = |filter: PensionerFilter| match filter {
            PensionerFilter::All => total,
            PensionerFilter::Active => active_count,
            PensionerFilter::Inactive => inactive_count,
            PensionerFilter::Enrolled => enrolled_count,
        };

        v_flex()
            .size_full()
            .min_h_0()
            .gap(Spacing::MD)
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap(Spacing::MD)
                    .justify_between()
                    .items_center()
                    .p(Spacing::LG)
                    .rounded(Radii::LG)
                    .bg(palette.surface)
                    .border_1()
                    .border_color(palette.border)
                    .child(
                        v_flex()
                            .min_w_0()
                            .gap(Spacing::XS)
                            .child(
                                h_flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(Spacing::SM)
                                    .child(
                                        Label::new("Pensionistas")
                                            .text_size(Typography::PAGE_TITLE)
                                            .font_bold()
                                            .text_color(palette.foreground),
                                    )
                                    .when(load == DataLoad::Ready, |row| {
                                        row.child(StatusBadge::new(
                                            StatusTone::Neutral,
                                            format!("{total} registrados"),
                                        ))
                                        .child(StatusBadge::new(
                                            StatusTone::Success,
                                            format!("{active_count} activos"),
                                        ))
                                        .child(StatusBadge::new(
                                            StatusTone::Info,
                                            format!("{enrolled_count} con huella"),
                                        ))
                                    }),
                            )
                            .when(load == DataLoad::Ready, |header| {
                                header.child(
                                    Label::new(if filtered {
                                        format!("Mostrando {count} de {total} pensionistas")
                                    } else {
                                        "Padrón general, estado biométrico y saldo de cada pensionista.".to_string()
                                    })
                                    .text_size(Typography::SM)
                                    .text_color(palette.muted_foreground),
                                )
                            })
                            .when(load == DataLoad::Loading, |header| {
                                header.child(loading::line("pensioner-count-loading", px(180.)))
                            }),
                    )
                    .when(permissions.create, |header| {
                        header.child(
                            AppButton::new("new-pensioner")
                                .primary()
                                .icon(IconName::Plus)
                                .label("Nuevo pensionista")
                                .on_click(cx.listener(|view, _, window, cx| {
                                    view.open_editor(None, window, cx)
                                })),
                        )
                    }),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .rounded(Radii::LG)
                    .bg(palette.surface)
                    .border_1()
                    .border_color(palette.border)
                    .overflow_hidden()
                    .child(
                        h_flex()
                            .w_full()
                            .p(Spacing::MD)
                            .gap(Spacing::SM)
                            .items_center()
                            .justify_between()
                            .flex_wrap()
                            .border_b_1()
                            .border_color(palette.border)
                            .child(
                                h_flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(Spacing::XXS)
                                    .p(Spacing::XXS)
                                    .rounded(Radii::MD)
                                    .bg(palette.surface_subtle)
                                    .border_1()
                                    .border_color(palette.border)
                                    .children(PensionerFilter::ALL.map(|filter| {
                                        let label = if load == DataLoad::Ready {
                                            format!("{} ({})", filter.label(), filter_count(filter))
                                        } else {
                                            filter.label().to_string()
                                        };
                                        let button = AppButton::new(SharedString::from(format!(
                                            "pensioner-filter-{filter:?}"
                                        )))
                                        .small()
                                        .label(label)
                                        .on_click(cx.listener(move |view, _, _, cx| {
                                            view.filter = filter;
                                            view.sync_table(cx);
                                        }));
                                        if self.filter == filter {
                                            button.primary()
                                        } else {
                                            button.tertiary()
                                        }
                                    })),
                            )
                            .child(
                                h_flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(Spacing::XS)
                                    .child(
                                        div().w(px(300.)).max_w_full().child(
                                            Input::new(&self.search_input)
                                                .small()
                                                .cleanable(true)
                                                .rounded(Radii::MD)
                                                .bg(palette.surface)
                                                .prefix(Icon::new(IconName::Search).xsmall()),
                                        ),
                                    )
                                    .when(filtered, |toolbar| {
                                        toolbar.child(
                                            AppButton::new("clear-pensioner-filters")
                                                .tertiary()
                                                .small()
                                                .label("Limpiar")
                                                .on_click(cx.listener(|view, _, window, cx| {
                                                    view.clear_filters(window, cx)
                                                })),
                                        )
                                    }),
                            ),
                    )
                    .child(
                        div().flex_1().min_h_0().min_w_0().child(match load {
                            DataLoad::Loading => div()
                                .p(Spacing::MD)
                                .child(loading::rows(
                                    "pensioner-list-loading",
                                    "Cargando pensionistas",
                                    5,
                                    cx,
                                ))
                                .into_any_element(),
                            DataLoad::Failed => div()
                                .p(Spacing::MD)
                                .child(
                                    Label::new("No se pudo cargar el listado de pensionistas.")
                                        .text_color(palette.muted_foreground),
                                )
                                .into_any_element(),
                            DataLoad::Idle | DataLoad::Ready => DataTable::new(&self.table)
                                .large()
                                .accessibility_label("Listado de pensionistas")
                                .bordered(false)
                                .scrollbar_visible(true, true)
                                .into_any_element(),
                        }),
                    ),
            )
    }
}

impl Render for PensionersView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let compact = window.viewport_size().width < px(640.0);
        let selected = self.selected.and_then(|selection| {
            self.store
                .read(cx)
                .ledger()
                .find_pensioner(selection.id)
                .cloned()
        });
        let content = match selected {
            Some(pensioner) => self.render_detail(&pensioner, cx).into_any_element(),
            None => self.render_list(cx).into_any_element(),
        };

        div()
            .id("pensioners-view")
            .track_focus(&self.focus)
            .size_full()
            .min_w_0()
            .min_h_0()
            .p(if compact { Spacing::MD } else { Spacing::XL })
            .child(content)
    }
}

fn account_status(pensioner: &Pensioner) -> StatusBadge {
    if pensioner.active {
        StatusBadge::new(StatusTone::Success, "Activo")
    } else {
        StatusBadge::new(StatusTone::Neutral, "Inactivo")
    }
}

fn fingerprint_status(pensioner: &Pensioner) -> StatusBadge {
    if pensioner.fingerprint_enrolled {
        StatusBadge::new(StatusTone::Success, "Registrada")
    } else {
        StatusBadge::new(StatusTone::Warning, "Pendiente")
    }
}

fn profile_metadata(pensioner: &Pensioner) -> Vec<String> {
    [
        (!pensioner.dni.is_empty()).then(|| format!("DNI {}", pensioner.dni)),
        pensioner.phone.clone(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

pub(crate) fn pensioner_initials(full_name: &str) -> String {
    let mut chars = full_name
        .split_whitespace()
        .filter_map(|part| part.chars().next())
        .map(|ch| ch.to_uppercase().to_string());
    match (chars.next(), chars.next()) {
        (Some(a), Some(b)) => format!("{a}{b}"),
        (Some(_), None) => full_name
            .trim()
            .chars()
            .take(2)
            .collect::<String>()
            .to_uppercase(),
        _ => "P".to_string(),
    }
}
