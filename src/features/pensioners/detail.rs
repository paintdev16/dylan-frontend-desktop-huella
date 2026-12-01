use gpui_kit::{
    component::{
        Icon, IconName, Sizable as _, StyledExt as _, h_flex,
        label::Label,
        select::{Select, SelectItem},
        table::{Column, ColumnSort, DataTable, TableDelegate, TableState},
        v_flex,
    },
    prelude::FluentBuilder as _,
    *,
};

use crate::{
    components::{
        button::AppButton,
        loading,
        metric_card::MetricCard,
        status_badge::{StatusBadge, StatusTone},
    },
    services::api::dining::PensionerPayment,
    state::store::{
        AttendanceRecord, CalendarDate, CashMovementKind, DataLoad, MonthlyPensionerSummary,
    },
    theme::{ActiveDylanTheme as _, MetricAccent, Radii, Spacing, Typography},
};

use super::{
    PensionersEvent, PensionersView, account_status, fingerprint_status,
    model::{Pensioner, format_soles},
    pensioner_initials, profile_metadata,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct MonthChoice {
    pub year: i32,
    pub month: u8,
}

impl MonthChoice {
    pub fn current() -> Self {
        let today = CalendarDate::today();
        Self {
            year: today.year,
            month: today.month,
        }
    }

    pub fn recent_months(current: Self) -> Vec<Self> {
        let mut year = current.year;
        let mut month = current.month;
        let mut items = Vec::with_capacity(12);
        for _ in 0..12 {
            items.push(Self { year, month });
            if month == 1 {
                month = 12;
                year -= 1;
            } else {
                month -= 1;
            }
        }
        items
    }

    pub const fn name(self) -> &'static str {
        month_name_es(self.month)
    }

    pub fn iso_prefix(self) -> String {
        format!("{:04}-{:02}", self.year, self.month)
    }

    pub fn matches_date(self, date: CalendarDate) -> bool {
        date.year == self.year && date.month == self.month
    }
}

impl SelectItem for MonthChoice {
    type Value = Self;

    fn title(&self) -> SharedString {
        SharedString::from(self.name())
    }

    fn value(&self) -> &Self::Value {
        self
    }
}

const fn month_name_es(month: u8) -> &'static str {
    match month {
        1 => "Enero",
        2 => "Febrero",
        3 => "Marzo",
        4 => "Abril",
        5 => "Mayo",
        6 => "Junio",
        7 => "Julio",
        8 => "Agosto",
        9 => "Septiembre",
        10 => "Octubre",
        11 => "Noviembre",
        12 => "Diciembre",
        _ => "",
    }
}

fn parse_month_label_year_month(raw: &str) -> Option<(i32, u8)> {
    let mut parts = raw.trim().split('/');
    let month: u8 = parts.next()?.parse().ok()?;
    let year: i32 = parts.next()?.parse().ok()?;
    (1..=12).contains(&month).then_some((year, month))
}

fn filter_monthly_through(
    rows: Vec<MonthlyPensionerSummary>,
    selected: MonthChoice,
) -> Vec<MonthlyPensionerSummary> {
    let selected_key = (selected.year, selected.month);
    rows.into_iter()
        .filter(|row| {
            parse_month_label_year_month(&row.month_label).is_none_or(|key| key <= selected_key)
        })
        .collect()
}

fn format_month_label(raw: &str) -> String {
    let mut parts = raw.split('/');
    let Some(month) = parts.next().and_then(|value| value.parse::<u8>().ok()) else {
        return raw.to_string();
    };
    let Some(year) = parts.next() else {
        return raw.to_string();
    };
    let name = month_name_es(month);
    if name.is_empty() {
        raw.to_string()
    } else {
        format!("{name} {year}")
    }
}

fn parse_iso_year_month(raw: &str) -> Option<(i32, u8)> {
    let mut parts = raw.trim().split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u8 = parts.next()?.parse().ok()?;
    (1..=12).contains(&month).then_some((year, month))
}

fn balance_through_month(
    current_balance_cents: i64,
    selected: MonthChoice,
    consumptions: &[AttendanceRecord],
    payments: &[PensionerPayment],
) -> i64 {
    let selected_key = (selected.year, selected.month);
    let later_consumption: i64 = consumptions
        .iter()
        .filter(|row| (row.date.year, row.date.month) > selected_key)
        .map(|row| row.consumption_cents)
        .sum();
    let later_payments: i64 = payments
        .iter()
        .filter(|row| {
            matches!(
                row.kind,
                CashMovementKind::TicketCredit | CashMovementKind::CashPayment
            ) && parse_iso_year_month(&row.service_date).is_some_and(|key| key > selected_key)
        })
        .map(|row| row.amount_cents)
        .sum();
    let later_net = later_payments.saturating_sub(later_consumption);
    current_balance_cents.saturating_sub(later_net)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum DetailTab {
    #[default]
    Consumptions,
    Payments,
    Monthly,
}

pub(super) struct DetailTables {
    consumptions: Entity<TableState<ConsumptionsHistoryTable>>,
    payments: Entity<TableState<PaymentsHistoryTable>>,
    monthly: Entity<TableState<MonthlyHistoryTable>>,
}

impl DetailTables {
    pub(super) fn new(window: &mut Window, cx: &mut Context<PensionersView>) -> Self {
        let consumptions = cx.new(|cx| {
            TableState::new(ConsumptionsHistoryTable::default(), window, cx)
                .col_movable(false)
                .row_selectable(false)
                .col_selectable(false)
                .cell_selectable(false)
        });
        let payments = cx.new(|cx| {
            TableState::new(PaymentsHistoryTable::default(), window, cx)
                .col_movable(false)
                .row_selectable(false)
                .col_selectable(false)
                .cell_selectable(false)
        });
        let monthly = cx.new(|cx| {
            TableState::new(MonthlyHistoryTable::default(), window, cx)
                .col_movable(false)
                .row_selectable(false)
                .col_selectable(false)
                .cell_selectable(false)
        });
        Self {
            consumptions,
            payments,
            monthly,
        }
    }
}

#[derive(Default)]
struct ConsumptionsHistoryTable {
    rows: Vec<AttendanceRecord>,
    sort: (usize, ColumnSort),
}

impl ConsumptionsHistoryTable {
    fn set_rows(&mut self, rows: Vec<AttendanceRecord>) {
        self.rows = rows;
        self.sort_rows();
    }

    fn sort_rows(&mut self) {
        let (column, direction) = self.sort;
        self.rows.sort_by(|left, right| {
            let order = match (column, direction) {
                (_, ColumnSort::Default) => right.id.cmp(&left.id),
                (0, _) => left.date.cmp(&right.date).then(left.id.cmp(&right.id)),
                (1, _) => left
                    .breakfasts
                    .cmp(&right.breakfasts)
                    .then(left.id.cmp(&right.id)),
                (2, _) => left
                    .lunches
                    .cmp(&right.lunches)
                    .then(left.id.cmp(&right.id)),
                (3, _) => left
                    .picked_up_by
                    .as_deref()
                    .unwrap_or_default()
                    .to_lowercase()
                    .cmp(
                        &right
                            .picked_up_by
                            .as_deref()
                            .unwrap_or_default()
                            .to_lowercase(),
                    )
                    .then(left.id.cmp(&right.id)),
                (4, _) => left
                    .extra_surcharge_cents
                    .cmp(&right.extra_surcharge_cents)
                    .then(left.id.cmp(&right.id)),
                _ => left
                    .consumption_cents
                    .cmp(&right.consumption_cents)
                    .then(left.id.cmp(&right.id)),
            };
            match direction {
                ColumnSort::Descending => order.reverse(),
                _ => order,
            }
        });
    }
}

impl TableDelegate for ConsumptionsHistoryTable {
    fn columns_count(&self, _: &App) -> usize {
        6
    }

    fn rows_count(&self, _: &App) -> usize {
        self.rows.len()
    }

    fn column(&self, index: usize, _: &App) -> Column {
        let (key, title, width) = [
            ("date", "Fecha", 130.),
            ("breakfasts", "Desayunos", 105.),
            ("lunches", "Almuerzos", 105.),
            ("picked_up_by", "Recogido por", 200.),
            ("taper", "Taper", 120.),
            ("amount", "Importe", 130.),
        ][index];
        Column::new(key, title).width(px(width)).sortable()
    }

    fn perform_sort(
        &mut self,
        column: usize,
        sort: ColumnSort,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) {
        self.sort = (column, sort);
        self.sort_rows();
        cx.notify();
    }

    fn render_td(
        &mut self,
        row: usize,
        column: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let palette = cx.dylan_theme().palette;
        let record = &self.rows[row];
        match column {
            0 => Label::new(record.date.format_iso())
                .text_size(Typography::SM)
                .font_medium()
                .text_color(palette.foreground)
                .into_any_element(),
            1 => Label::new(record.breakfasts.to_string())
                .text_size(Typography::SM)
                .text_color(if record.breakfasts > 0 {
                    palette.foreground
                } else {
                    palette.muted_foreground
                })
                .into_any_element(),
            2 => Label::new(record.lunches.to_string())
                .text_size(Typography::SM)
                .text_color(if record.lunches > 0 {
                    palette.foreground
                } else {
                    palette.muted_foreground
                })
                .into_any_element(),
            3 => match pickup_display(record.picked_up_by.as_deref()) {
                Some(name) => StatusBadge::new(StatusTone::Info, name).into_any_element(),
                None => Label::new("Titular")
                    .text_size(Typography::SM)
                    .text_color(palette.muted_foreground)
                    .into_any_element(),
            },
            4 => match taper_display(record.extra_surcharge_cents) {
                Some(label) => StatusBadge::new(StatusTone::Warning, label).into_any_element(),
                None => Label::new("—")
                    .text_size(Typography::SM)
                    .text_color(palette.muted_foreground)
                    .into_any_element(),
            },
            _ => Label::new(format_soles(record.consumption_cents))
                .text_size(Typography::SM)
                .font_semibold()
                .text_color(palette.foreground)
                .into_any_element(),
        }
    }

    fn render_empty(
        &mut self,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        h_flex().size_full().justify_center().child(
            Label::new("No hay consumos registrados.")
                .text_size(Typography::SM)
                .text_color(cx.dylan_theme().palette.muted_foreground),
        )
    }

    fn cell_label(&self, row: usize, column: usize, _: &App) -> Option<SharedString> {
        let record = self.rows.get(row)?;
        let text = match column {
            0 => record.date.format_iso(),
            1 => record.breakfasts.to_string(),
            2 => record.lunches.to_string(),
            3 => pickup_display(record.picked_up_by.as_deref())
                .unwrap_or("Titular")
                .to_owned(),
            4 => taper_display(record.extra_surcharge_cents).unwrap_or_else(|| "—".to_owned()),
            _ => format_soles(record.consumption_cents),
        };
        Some(text.into())
    }
}

#[derive(Default)]
struct PaymentsHistoryTable {
    rows: Vec<PensionerPayment>,
    sort: (usize, ColumnSort),
}

impl PaymentsHistoryTable {
    fn set_rows(&mut self, rows: Vec<PensionerPayment>) {
        self.rows = rows;
        self.sort_rows();
    }

    fn sort_rows(&mut self) {
        let (column, direction) = self.sort;
        self.rows.sort_by(|left, right| {
            let order = match (column, direction) {
                (_, ColumnSort::Default) => right
                    .service_date
                    .cmp(&left.service_date)
                    .then(right.code.cmp(&left.code)),
                (0, _) => left
                    .service_date
                    .cmp(&right.service_date)
                    .then(left.code.cmp(&right.code)),
                (1, _) => left.code.cmp(&right.code),
                (4, _) => left
                    .amount_cents
                    .cmp(&right.amount_cents)
                    .then(left.code.cmp(&right.code)),
                _ => left.service_date.cmp(&right.service_date),
            };
            match direction {
                ColumnSort::Descending => order.reverse(),
                _ => order,
            }
        });
    }
}

impl TableDelegate for PaymentsHistoryTable {
    fn columns_count(&self, _: &App) -> usize {
        5
    }

    fn rows_count(&self, _: &App) -> usize {
        self.rows.len()
    }

    fn column(&self, index: usize, _: &App) -> Column {
        let (key, title, width, sortable) = [
            ("date", "Fecha", 130., true),
            ("code", "Código", 115., true),
            ("kind", "Tipo", 150., false),
            ("detail", "Detalle", 210., false),
            ("amount", "Importe", 130., true),
        ][index];
        let column = Column::new(key, title).width(px(width));
        if sortable { column.sortable() } else { column }
    }

    fn perform_sort(
        &mut self,
        column: usize,
        sort: ColumnSort,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) {
        self.sort = (column, sort);
        self.sort_rows();
        cx.notify();
    }

    fn render_td(
        &mut self,
        row: usize,
        column: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let palette = cx.dylan_theme().palette;
        let record = &self.rows[row];
        match column {
            0 => Label::new(record.service_date.clone())
                .text_size(Typography::SM)
                .font_medium()
                .text_color(palette.foreground)
                .into_any_element(),
            1 => Label::new(record.code.clone())
                .text_size(Typography::XS)
                .font_semibold()
                .text_color(palette.brand_accent)
                .into_any_element(),
            2 => {
                let (tone, label) = if record.kind == CashMovementKind::TicketCredit {
                    (StatusTone::Info, "Tickets físicos")
                } else {
                    (StatusTone::Success, "Efectivo")
                };
                StatusBadge::new(tone, label).into_any_element()
            }
            3 => {
                let detail = if record.kind == CashMovementKind::TicketCredit {
                    format!(
                        "{} ticket(s) × {}",
                        record.ticket_count.unwrap_or_default(),
                        format_soles(record.ticket_unit_cents.unwrap_or_default())
                    )
                } else {
                    "Pago en efectivo".to_string()
                };
                Label::new(detail)
                    .text_size(Typography::SM)
                    .text_color(palette.muted_foreground)
                    .into_any_element()
            }
            _ => Label::new(format_soles(record.amount_cents))
                .text_size(Typography::SM)
                .font_semibold()
                .text_color(palette.success.foreground)
                .into_any_element(),
        }
    }

    fn render_empty(
        &mut self,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        h_flex().size_full().justify_center().child(
            Label::new("No hay abonos registrados.")
                .text_size(Typography::SM)
                .text_color(cx.dylan_theme().palette.muted_foreground),
        )
    }

    fn cell_label(&self, row: usize, column: usize, _: &App) -> Option<SharedString> {
        let record = self.rows.get(row)?;
        let text = match column {
            0 => record.service_date.clone(),
            1 => record.code.clone(),
            2 => record.kind.label().to_owned(),
            3 => {
                if record.kind == CashMovementKind::TicketCredit {
                    format!(
                        "{} ticket(s) × {}",
                        record.ticket_count.unwrap_or_default(),
                        format_soles(record.ticket_unit_cents.unwrap_or_default())
                    )
                } else {
                    "Pago en efectivo".to_string()
                }
            }
            _ => format_soles(record.amount_cents),
        };
        Some(text.into())
    }
}

#[derive(Default)]
struct MonthlyHistoryTable {
    rows: Vec<MonthlyPensionerSummary>,
    can_view_consumptions: bool,
    can_view_tickets: bool,
}

impl MonthlyHistoryTable {
    fn set_rows(
        &mut self,
        rows: Vec<MonthlyPensionerSummary>,
        can_view_consumptions: bool,
        can_view_tickets: bool,
    ) {
        self.rows = rows;
        self.can_view_consumptions = can_view_consumptions;
        self.can_view_tickets = can_view_tickets;
    }
}

impl TableDelegate for MonthlyHistoryTable {
    fn columns_count(&self, _: &App) -> usize {
        5
    }

    fn rows_count(&self, _: &App) -> usize {
        self.rows.len()
    }

    fn column(&self, index: usize, _: &App) -> Column {
        let (key, title, width) = [
            ("month", "Mes", 110.),
            ("consumed", "Consumido", 130.),
            ("tickets", "Tickets", 180.),
            ("cash", "Efectivo", 120.),
            ("balance", "Balance del mes", 170.),
        ][index];
        Column::new(key, title).width(px(width))
    }

    fn render_td(
        &mut self,
        row: usize,
        column: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let palette = cx.dylan_theme().palette;
        let item = &self.rows[row];
        match column {
            0 => Label::new(format_month_label(&item.month_label))
                .text_size(Typography::SM)
                .font_semibold()
                .text_color(palette.foreground)
                .into_any_element(),
            1 => Label::new(if self.can_view_consumptions {
                format_soles(item.consumed_cents)
            } else {
                "—".to_string()
            })
            .text_size(Typography::SM)
            .text_color(palette.foreground)
            .into_any_element(),
            2 => Label::new(if self.can_view_tickets {
                format!(
                    "{} ({})",
                    item.tickets_count,
                    format_soles(item.tickets_cents)
                )
            } else {
                "—".to_string()
            })
            .text_size(Typography::SM)
            .text_color(palette.foreground)
            .into_any_element(),
            3 => Label::new(if self.can_view_tickets {
                format_soles(item.cash_paid_cents)
            } else {
                "—".to_string()
            })
            .text_size(Typography::SM)
            .text_color(palette.muted_foreground)
            .into_any_element(),
            _ => {
                if !(self.can_view_consumptions && self.can_view_tickets) {
                    Label::new("—")
                        .text_size(Typography::SM)
                        .text_color(palette.muted_foreground)
                        .into_any_element()
                } else if item.net_balance_cents > 0 {
                    StatusBadge::new(
                        StatusTone::Success,
                        format!("+{} a favor", format_soles(item.net_balance_cents)),
                    )
                    .into_any_element()
                } else if item.net_balance_cents < 0 {
                    StatusBadge::new(
                        StatusTone::Error,
                        format!(
                            "-{} deuda",
                            format_soles(item.net_balance_cents.saturating_abs())
                        ),
                    )
                    .into_any_element()
                } else {
                    StatusBadge::new(StatusTone::Neutral, "Al día").into_any_element()
                }
            }
        }
    }

    fn render_empty(
        &mut self,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        h_flex().size_full().justify_center().child(
            Label::new("Sin actividad mensual registrada.")
                .text_size(Typography::SM)
                .text_color(cx.dylan_theme().palette.muted_foreground),
        )
    }

    fn cell_label(&self, row: usize, column: usize, _: &App) -> Option<SharedString> {
        let item = self.rows.get(row)?;
        let text = match column {
            0 => item.month_label.clone(),
            1 => format_soles(item.consumed_cents),
            2 => format!(
                "{} ({})",
                item.tickets_count,
                format_soles(item.tickets_cents)
            ),
            3 => format_soles(item.cash_paid_cents),
            _ => format_soles(item.net_balance_cents),
        };
        Some(text.into())
    }
}

impl PensionersView {
    pub(super) fn sync_detail_tables(&mut self, cx: &mut Context<Self>) {
        let Some(selected) = self.selected else {
            return;
        };
        let selected_month = self.detail_month;
        let month_prefix = selected_month.iso_prefix();
        let can_view_payments = self.session.read(cx).can_view_pensioner_payments();
        let (consumptions, payments, monthly, has_consumptions, has_payments) = {
            let store = self.store.read(cx);
            let history = store
                .pensioner_history(selected.id)
                .and_then(|query| query.value.as_ref());
            let consumptions = history
                .and_then(|h| h.consumptions.as_deref())
                .map(|rows| {
                    rows.iter()
                        .filter(|row| selected_month.matches_date(row.date))
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();
            let has_consumptions = history.is_some_and(|h| h.consumptions.is_some());
            let payments = if can_view_payments {
                history
                    .and_then(|h| h.payments.as_deref())
                    .map(|rows| {
                        rows.iter()
                            .filter(|row| row.service_date.starts_with(&month_prefix))
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            let has_payments = can_view_payments && history.is_some_and(|h| h.payments.is_some());
            let monthly = history.map_or_else(Vec::new, |h| {
                filter_monthly_through(h.monthly(), selected_month)
            });
            (
                consumptions,
                payments,
                monthly,
                has_consumptions,
                has_payments,
            )
        };

        self.detail_tables.consumptions.update(cx, |table, cx| {
            table.delegate_mut().set_rows(consumptions);
            cx.notify();
        });
        self.detail_tables.payments.update(cx, |table, cx| {
            table.delegate_mut().set_rows(payments);
            cx.notify();
        });
        self.detail_tables.monthly.update(cx, |table, cx| {
            table
                .delegate_mut()
                .set_rows(monthly, has_consumptions, has_payments);
            cx.notify();
        });
    }

    pub(super) fn render_detail(
        &self,
        pensioner: &Pensioner,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let palette = cx.dylan_theme().palette;
        let id = pensioner.id;
        let permissions = self.session.read(cx).pensioner_permissions();
        let query = self.store.read(cx).pensioner_history(id);
        let history = query.and_then(|query| query.value.as_ref());
        let history_loading = query.is_some_and(|query| query.status() == DataLoad::Loading);
        let history_error = query.and_then(|query| query.error.clone());
        let pensioner = history.map_or(pensioner, |history| &history.pensioner);
        let consumptions = history.and_then(|history| history.consumptions.as_deref());
        let payments = history.and_then(|history| history.payments.as_deref());
        let can_view_consumptions = consumptions.is_some();
        let can_view_tickets =
            payments.is_some() && self.session.read(cx).can_view_pensioner_payments();
        let selected_month = self.detail_month;
        let is_current_month = selected_month == MonthChoice::current();
        let month_prefix = selected_month.iso_prefix();
        let month_label = selected_month.name();
        let consumptions_count = consumptions.map_or(0, |rows| {
            rows.iter()
                .filter(|row| selected_month.matches_date(row.date))
                .count()
        });
        let payments_count = payments.map_or(0, |rows| {
            rows.iter()
                .filter(|row| row.service_date.starts_with(&month_prefix))
                .count()
        });
        let monthly_rows = history.map_or_else(Vec::new, |history| {
            filter_monthly_through(history.monthly(), selected_month)
        });
        let monthly_count = monthly_rows.len();
        let can_view_monthly = can_view_consumptions || can_view_tickets;

        let monthly_consumption = consumptions
            .unwrap_or_default()
            .iter()
            .filter(|row| selected_month.matches_date(row.date))
            .map(|row| row.consumption_cents)
            .sum();
        let (monthly_tickets_count, monthly_tickets_cents) = payments
            .unwrap_or_default()
            .iter()
            .filter(|row| {
                row.kind == CashMovementKind::TicketCredit
                    && row.service_date.starts_with(&month_prefix)
            })
            .fold((0u32, 0i64), |(count, cents), row| {
                (
                    count.saturating_add(row.ticket_count.unwrap_or_default()),
                    cents.saturating_add(row.amount_cents),
                )
            });

        let (shown_credit_cents, shown_debt_cents, balance_subtitle) =
            if is_current_month || !(can_view_consumptions && can_view_tickets) {
                (
                    pensioner.credit_cents(),
                    pensioner.debt_cents(),
                    "Saldo actual".to_string(),
                )
            } else {
                let balance = balance_through_month(
                    pensioner.balance_cents,
                    selected_month,
                    consumptions.unwrap_or_default(),
                    payments.unwrap_or_default(),
                );
                (
                    balance.max(0),
                    balance.min(0).saturating_abs(),
                    format!("Acumulado a {month_label}"),
                )
            };

        let mut metadata = vec![pensioner.code()];
        metadata.extend(profile_metadata(pensioner));
        let info = metadata.join(" · ");
        let initials = pensioner_initials(&pensioner.full_name);

        let available_tabs: Vec<(DetailTab, &'static str, usize)> = [
            can_view_consumptions.then_some((
                DetailTab::Consumptions,
                "Historial de consumos",
                consumptions_count,
            )),
            can_view_tickets.then_some((
                DetailTab::Payments,
                "Historial de abonos",
                payments_count,
            )),
            can_view_monthly.then_some((DetailTab::Monthly, "Desglose mensual", monthly_count)),
        ]
        .into_iter()
        .flatten()
        .collect();

        let active_tab = if available_tabs
            .iter()
            .any(|(tab, _, _)| *tab == self.detail_tab)
        {
            self.detail_tab
        } else {
            available_tabs
                .first()
                .map_or(DetailTab::Consumptions, |(tab, _, _)| *tab)
        };

        v_flex()
            .id(("pensioner-sheet", id.0 as usize))
            .size_full()
            .min_h_0()
            .gap(Spacing::MD)
            .child(
                v_flex()
                    .w_full()
                    .gap(Spacing::MD)
                    .p(Spacing::LG)
                    .rounded(Radii::LG)
                    .bg(palette.surface)
                    .border_1()
                    .border_color(palette.border)
                    .child(
                        h_flex()
                            .w_full()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap(Spacing::SM)
                            .child(
                                AppButton::new("back-to-pensioners")
                                    .tertiary()
                                    .small()
                                    .icon(IconName::ArrowLeft)
                                    .label("Volver al listado")
                                    .on_click(cx.listener(|view, _, window, cx| {
                                        view.focus(window, cx);
                                        cx.emit(PensionersEvent::Cleared);
                                    })),
                            )
                            .child(
                                h_flex()
                                    .flex_wrap()
                                    .gap(Spacing::XS)
                                    .when(permissions.update, |actions| {
                                        actions.child(
                                            AppButton::new("edit-pensioner-detail")
                                                .secondary()
                                                .small()
                                                .label("Editar")
                                                .on_click(cx.listener(
                                                    move |view, _, window, cx| {
                                                        view.open_editor(Some(id), window, cx)
                                                    },
                                                )),
                                        )
                                    })
                                    .when(
                                        permissions.enroll && pensioner.can_enroll_fingerprint(),
                                        |actions| {
                                            actions.child(
                                                AppButton::new("enroll-pensioner-detail")
                                                    .primary()
                                                    .small()
                                                    .label("Registrar huella")
                                                    .on_click(cx.listener(move |_, _, _, cx| {
                                                        cx.emit(PensionersEvent::OpenEnrollment(id))
                                                    })),
                                            )
                                        },
                                    ),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap(Spacing::MD)
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap(Spacing::MD)
                                    .min_w_0()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .flex_shrink_0()
                                            .size(px(48.0))
                                            .rounded(Radii::FULL)
                                            .bg(palette.brand.primary_gradient())
                                            .child(
                                                Label::new(initials)
                                                    .text_size(Typography::LG)
                                                    .font_bold()
                                                    .text_color(palette.brand.gradient_foreground),
                                            ),
                                    )
                                    .child(
                                        v_flex()
                                            .min_w_0()
                                            .gap(Spacing::XXS)
                                            .child(
                                                h_flex()
                                                    .flex_wrap()
                                                    .items_center()
                                                    .gap(Spacing::SM)
                                                    .child(
                                                        Label::new(pensioner.full_name.clone())
                                                            .text_size(Typography::XL)
                                                            .font_bold()
                                                            .text_color(palette.foreground),
                                                    )
                                                    .child(account_status(pensioner))
                                                    .child(fingerprint_status(pensioner)),
                                            )
                                            .child(
                                                Label::new(info)
                                                    .text_size(Typography::SM)
                                                    .text_color(palette.muted_foreground),
                                            ),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap(Spacing::XS)
                                    .px(Spacing::MD)
                                    .py(Spacing::XS)
                                    .rounded(Radii::MD)
                                    .bg(palette.surface_subtle)
                                    .border_1()
                                    .border_color(palette.border)
                                    .child(
                                        Icon::new(IconName::Info)
                                            .xsmall()
                                            .text_color(palette.brand_accent),
                                    )
                                    .child(
                                        Label::new(format!(
                                            "Tickets registrados: {}",
                                            pensioner.tickets_balance
                                        ))
                                        .text_size(Typography::SM)
                                        .font_medium()
                                        .text_color(palette.foreground),
                                    ),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap(Spacing::SM)
                    .child(
                        h_flex()
                            .w_full()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap(Spacing::SM)
                            .child(
                                Label::new(format!("Resumen de {month_label}"))
                                    .text_size(Typography::LG)
                                    .font_semibold()
                                    .text_color(palette.foreground),
                            )
                            .child(
                                div().w(px(168.0)).child(
                                    Select::new(&self.detail_month_select)
                                        .id("pensioner-detail-month")
                                        .small()
                                        .w_full()
                                        .icon(IconName::Calendar)
                                        .accessibility_label("Seleccionar mes"),
                                ),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .flex_wrap()
                            .items_stretch()
                            .gap(Spacing::MD)
                            .when(can_view_consumptions, |row| {
                                row.child(
                                    MetricCard::new(
                                        MetricAccent::Neutral,
                                        "Consumo del mes",
                                        format_soles(monthly_consumption),
                                    )
                                    .icon(IconName::FileText)
                                    .subtitle(month_label),
                                )
                            })
                            .when(can_view_tickets, |row| {
                                row.child(
                                    MetricCard::new(
                                        MetricAccent::TicketsReceived,
                                        "Abonos con tickets del mes",
                                        monthly_tickets_count.to_string(),
                                    )
                                    .icon(IconName::Info)
                                    .subtitle(format!(
                                        "{month_label} · {}",
                                        format_soles(monthly_tickets_cents)
                                    )),
                                )
                            })
                            .child(
                                MetricCard::new(
                                    MetricAccent::CreditBalance,
                                    "Saldo a favor",
                                    format_soles(shown_credit_cents),
                                )
                                .icon(IconName::Check)
                                .subtitle(balance_subtitle.clone()),
                            )
                            .child(
                                MetricCard::new(
                                    MetricAccent::PendingDebt,
                                    "Deuda pendiente",
                                    format_soles(shown_debt_cents),
                                )
                                .icon(IconName::TriangleAlert)
                                .subtitle(balance_subtitle),
                            ),
                    ),
            )
            .when_some(history_error, |detail, error| {
                detail.child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .gap(Spacing::SM)
                        .p(Spacing::MD)
                        .rounded(Radii::MD)
                        .bg(palette.error.tint)
                        .border_1()
                        .border_color(palette.error.border)
                        .child(
                            Label::new(error)
                                .text_size(Typography::SM)
                                .text_color(palette.error.foreground),
                        )
                        .child(
                            AppButton::new("retry-pensioner-history")
                                .secondary()
                                .small()
                                .label("Reintentar")
                                .on_click(cx.listener(|view, _, _, cx| view.load_data(true, cx))),
                        ),
                )
            })
            .when(history_loading && available_tabs.is_empty(), |detail| {
                detail.child(
                    div()
                        .p(Spacing::MD)
                        .rounded(Radii::LG)
                        .bg(palette.surface)
                        .border_1()
                        .border_color(palette.border)
                        .child(loading::rows(
                            "pensioner-history-loading",
                            "Cargando historial del pensionista",
                            4,
                            cx,
                        )),
                )
            })
            .when(!available_tabs.is_empty(), |detail| {
                detail.child(
                    v_flex()
                        .flex_1()
                        .min_h(px(260.0))
                        .min_w_0()
                        .rounded(Radii::LG)
                        .bg(palette.surface)
                        .border_1()
                        .border_color(palette.border)
                        .overflow_hidden()
                        .child(
                            h_flex()
                                .w_full()
                                .flex_wrap()
                                .items_center()
                                .justify_between()
                                .gap(Spacing::SM)
                                .p(Spacing::MD)
                                .border_b_1()
                                .border_color(palette.border)
                                .child(h_flex().flex_wrap().gap(Spacing::XS).children(
                                    available_tabs.into_iter().map(|(tab, label, count)| {
                                        let active = tab == active_tab;
                                        let button = AppButton::new(SharedString::from(format!(
                                            "detail-tab-{tab:?}"
                                        )))
                                        .small()
                                        .label(format!("{label} ({count})"))
                                        .on_click(cx.listener(move |view, _, _, cx| {
                                            if view.detail_tab != tab {
                                                view.detail_tab = tab;
                                                cx.notify();
                                            }
                                        }));
                                        if active {
                                            button.primary()
                                        } else {
                                            button.secondary()
                                        }
                                    }),
                                ))
                                .when(history_loading, |header| {
                                    header.child(
                                        StatusBadge::new(StatusTone::Info, "Actualizando…")
                                            .loading(true),
                                    )
                                }),
                        )
                        .child(
                            div().flex_1().min_h_0().min_w_0().child(match active_tab {
                                DetailTab::Consumptions => {
                                    DataTable::new(&self.detail_tables.consumptions)
                                        .large()
                                        .accessibility_label("Historial de consumos")
                                        .bordered(false)
                                        .scrollbar_visible(true, true)
                                        .into_any_element()
                                }
                                DetailTab::Payments => DataTable::new(&self.detail_tables.payments)
                                    .large()
                                    .accessibility_label("Historial de abonos")
                                    .bordered(false)
                                    .scrollbar_visible(true, true)
                                    .into_any_element(),
                                DetailTab::Monthly => DataTable::new(&self.detail_tables.monthly)
                                    .large()
                                    .accessibility_label("Desglose mensual")
                                    .bordered(false)
                                    .scrollbar_visible(true, true)
                                    .into_any_element(),
                            }),
                        ),
                )
            })
    }
}

fn pickup_display(picked_up_by: Option<&str>) -> Option<&str> {
    picked_up_by.map(str::trim).filter(|name| !name.is_empty())
}

fn taper_display(extra_surcharge_cents: i64) -> Option<String> {
    (extra_surcharge_cents > 0).then(|| format!("+{}", format_soles(extra_surcharge_cents)))
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::select::SelectItem;

    use crate::{
        features::pensioners::{SelectionSource, model::PensionerId},
        services::api::dining::PensionerPayment,
        state::store::{AttendanceRecord, CalendarDate, CashMovementKind, MonthlyPensionerSummary},
    };

    use super::{
        MonthChoice, balance_through_month, filter_monthly_through, format_month_label,
        pensioner_initials, pickup_display, taper_display,
    };

    fn sample_consumption(id: u64, year: i32, month: u8, cents: i64) -> AttendanceRecord {
        AttendanceRecord {
            id,
            idempotency_key: format!("k-{id}"),
            pensioner_id: PensionerId(1),
            pensioner_code: "P-1".into(),
            pensioner_name: "Demo".into(),
            breakfasts: 0,
            lunches: 1,
            items: vec![],
            item_prices: vec![],
            has_consumptions: true,
            has_payments: false,
            has_balance: true,
            picked_up_by: None,
            consumption_cents: cents,
            extra_surcharge_cents: 0,
            tickets_count: 0,
            ticket_unit_cents: 0,
            ticket_amount_cents: 0,
            balance_before_cents: 0,
            balance_after_cents: 0,
            cash_session_id: None,
            movement_code: None,
            source: SelectionSource::ManualSearch,
            operator_name: "Op".into(),
            date: CalendarDate::new(year, month, 10).unwrap(),
            recorded_at: format!("{year:04}-{month:02}-10 12:00"),
        }
    }

    #[test]
    fn formats_initials_and_third_party_pickup_cleanly() {
        assert_eq!(pensioner_initials("Ana Lucía Quispe"), "AL");
        assert_eq!(pensioner_initials("bb"), "BB");
        assert_eq!(pensioner_initials("  "), "P");

        assert_eq!(pickup_display(Some(" Ana Ramos ")), Some("Ana Ramos"));
        assert_eq!(pickup_display(Some("   ")), None);
        assert_eq!(pickup_display(None), None);

        assert_eq!(taper_display(0), None);
        assert_eq!(taper_display(200).as_deref(), Some("+S/ 2.00"));
    }

    #[test]
    fn month_select_uses_spanish_month_names_only() {
        let months = MonthChoice::recent_months(MonthChoice {
            year: 2026,
            month: 12,
        });
        assert_eq!(months.len(), 12);
        assert_eq!(months[0].title().as_ref(), "Diciembre");
        assert_eq!(months[0].iso_prefix(), "2026-12");
        assert_eq!(months[11].title().as_ref(), "Enero");
        assert_eq!(months[11].iso_prefix(), "2026-01");

        let mid_year = MonthChoice::recent_months(MonthChoice {
            year: 2026,
            month: 3,
        });
        assert_eq!(mid_year[0].title().as_ref(), "Marzo");
        assert_eq!(mid_year[0].iso_prefix(), "2026-03");
        assert_eq!(mid_year[3].title().as_ref(), "Diciembre");
        assert_eq!(mid_year[3].iso_prefix(), "2025-12");
        assert_eq!(mid_year[11].title().as_ref(), "Abril");
        assert_eq!(mid_year[11].iso_prefix(), "2025-04");

        assert_eq!(format_month_label("01/2026"), "Enero 2026");
    }

    #[test]
    fn historical_month_balance_includes_previous_months_and_excludes_later_ones() {
        // Octubre: +50.00 abono, -30.00 consumo => acumulado +20.00
        // Noviembre: -27.00 consumo => acumulado -7.00 (deuda 7.00)
        // Diciembre: +220.00 abono, -20.00 consumo => actual +193.00
        let consumptions = vec![
            sample_consumption(1, 2026, 10, 3_000),
            sample_consumption(2, 2026, 11, 2_700),
            sample_consumption(3, 2026, 12, 2_000),
        ];
        let payments = vec![
            serde_json::from_str::<PensionerPayment>(
                r#"{"id":1,"type":"ticket_credit","code":"MOV-1","service_date":"2026-10-05","amount_cents":5000,"ticket_count":5,"ticket_unit_cents":1000}"#,
            )
            .unwrap(),
            serde_json::from_str::<PensionerPayment>(
                r#"{"id":2,"type":"ticket_credit","code":"MOV-2","service_date":"2026-12-01","amount_cents":22000,"ticket_count":22,"ticket_unit_cents":1000}"#,
            )
            .unwrap(),
        ];
        assert_eq!(payments[0].kind, CashMovementKind::TicketCredit);

        let current_balance = 19_300;
        assert_eq!(
            balance_through_month(
                current_balance,
                MonthChoice {
                    year: 2026,
                    month: 12
                },
                &consumptions,
                &payments
            ),
            19_300
        );
        assert_eq!(
            balance_through_month(
                current_balance,
                MonthChoice {
                    year: 2026,
                    month: 11
                },
                &consumptions,
                &payments
            ),
            -700
        );
        assert_eq!(
            balance_through_month(
                current_balance,
                MonthChoice {
                    year: 2026,
                    month: 10
                },
                &consumptions,
                &payments
            ),
            2_000
        );
    }

    #[test]
    fn monthly_breakdown_filters_to_selected_month_and_earlier() {
        let row = |label: &str| MonthlyPensionerSummary {
            month_label: label.to_string(),
            consumed_cents: 0,
            cash_paid_cents: 0,
            tickets_count: 0,
            tickets_cents: 0,
            net_balance_cents: 0,
        };
        let rows = vec![row("12/2026"), row("11/2026"), row("10/2026")];
        let filtered = filter_monthly_through(
            rows,
            MonthChoice {
                year: 2026,
                month: 11,
            },
        );
        let labels: Vec<&str> = filtered.iter().map(|r| r.month_label.as_str()).collect();
        assert_eq!(labels, vec!["11/2026", "10/2026"]);
    }
}
