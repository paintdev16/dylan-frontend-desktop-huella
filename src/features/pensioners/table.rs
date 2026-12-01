use std::collections::HashSet;

use gpui_kit::{
    component::{
        IconName, Sizable as _, StyledExt as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        label::Label,
        menu::{DropdownMenu as _, PopupMenuItem},
        table::{Column, ColumnSort, TableDelegate, TableState},
        v_flex,
    },
    prelude::FluentBuilder as _,
    *,
};

use crate::{
    components::button::AppButton,
    state::session::PensionerPermissions,
    theme::{ActiveDylanTheme as _, Radii, Spacing, Typography},
};

use super::{
    PensionersEvent, PensionersView, account_status, fingerprint_status,
    model::{Pensioner, PensionerId, format_soles},
    pensioner_initials,
};

pub(super) struct PensionersTable {
    owner: WeakEntity<PensionersView>,
    rows: Vec<Pensioner>,
    permissions: PensionerPermissions,
    sort: (usize, ColumnSort),
    visible_balances: HashSet<PensionerId>,
}

impl PensionersTable {
    pub fn new(owner: WeakEntity<PensionersView>, rows: Vec<Pensioner>) -> Self {
        Self {
            owner,
            rows,
            permissions: PensionerPermissions::default(),
            sort: (0, ColumnSort::Default),
            visible_balances: HashSet::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn set_rows(&mut self, rows: Vec<Pensioner>, permissions: PensionerPermissions) {
        self.rows = rows;
        self.permissions = permissions;
        self.sort_rows();
    }

    pub fn hide_balances(&mut self) {
        self.visible_balances.clear();
    }

    fn sort_rows(&mut self) {
        let (column, direction) = self.sort;
        self.rows.sort_by(|left, right| {
            let order = match (column, direction) {
                (_, ColumnSort::Default) => left.id.cmp(&right.id),
                (1, _) => left.phone.cmp(&right.phone),
                (2, _) => left.active.cmp(&right.active),
                (3, _) => left.fingerprint_enrolled.cmp(&right.fingerprint_enrolled),
                _ => left
                    .full_name
                    .to_lowercase()
                    .cmp(&right.full_name.to_lowercase()),
            }
            .then(left.id.cmp(&right.id));
            match direction {
                ColumnSort::Descending => order.reverse(),
                _ => order,
            }
        });
    }

    fn actions(&self, pensioner: &Pensioner) -> impl IntoElement {
        let id = pensioner.id;
        let active = pensioner.active;
        let can_update = self.permissions.update;
        let can_enroll = self.permissions.enroll && pensioner.can_enroll_fingerprint();
        let has_menu = can_update || can_enroll;
        let owner = self.owner.clone();
        let menu_owner = owner.clone();

        h_flex()
            .items_center()
            .gap(Spacing::XS)
            .child(
                AppButton::new(("pensioner-detail", id.0 as usize))
                    .secondary()
                    .xsmall()
                    .label("Ver ficha")
                    .on_click(move |_, _, cx| {
                        let _ = owner.update(cx, |_, cx| cx.emit(PensionersEvent::Selected(id)));
                    }),
            )
            .when(has_menu, |actions| {
                actions.child(
                    Button::new(("pensioner-more", id.0 as usize))
                        .ghost()
                        .xsmall()
                        .icon(IconName::Ellipsis)
                        .accessibility_label("Más acciones")
                        .tooltip("Más acciones")
                        .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
                            if can_update {
                                let edit_owner = menu_owner.clone();
                                menu = menu.item(PopupMenuItem::new("Editar datos").on_click(
                                    move |_, window, cx| {
                                        let _ = edit_owner.update(cx, |view, cx| {
                                            view.open_editor(Some(id), window, cx)
                                        });
                                    },
                                ));
                            }
                            if can_enroll {
                                let enroll_owner = menu_owner.clone();
                                menu = menu.item(PopupMenuItem::new("Registrar huella").on_click(
                                    move |_, _, cx| {
                                        let _ = enroll_owner.update(cx, |_, cx| {
                                            cx.emit(PensionersEvent::OpenEnrollment(id))
                                        });
                                    },
                                ));
                            }
                            if can_update {
                                let status_owner = menu_owner.clone();
                                menu = menu.separator().item(
                                    PopupMenuItem::new(if active {
                                        "Desactivar pensionista"
                                    } else {
                                        "Activar pensionista"
                                    })
                                    .on_click(
                                        move |_, window, cx| {
                                            let _ = status_owner.update(cx, |view, cx| {
                                                view.confirm_status(id, window, cx)
                                            });
                                        },
                                    ),
                                );
                            }
                            menu
                        }),
                )
            })
    }

    fn balance_cell(
        &self,
        pensioner: &Pensioner,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let id = pensioner.id;
        let visible = self.visible_balances.contains(&id);
        let balance = pensioner.balance_cents;
        let palette = cx.dylan_theme().palette;
        let color = if balance < 0 {
            palette.error.foreground
        } else {
            palette.success.foreground
        };
        h_flex()
            .items_center()
            .gap(Spacing::XS)
            .child(
                Label::new(if visible {
                    format_soles(balance)
                } else {
                    "••••".to_owned()
                })
                .font_medium()
                .text_color(color),
            )
            .child(
                AppButton::new(("toggle-balance", id.0 as usize))
                    .xsmall()
                    .tertiary()
                    .icon(if visible {
                        IconName::EyeOff
                    } else {
                        IconName::Eye
                    })
                    .tooltip(if visible {
                        "Ocultar importe"
                    } else {
                        "Mostrar importe"
                    })
                    .on_click(cx.listener(move |table, _, _, cx| {
                        let balances = &mut table.delegate_mut().visible_balances;
                        if !balances.remove(&id) {
                            balances.insert(id);
                        }
                        cx.notify();
                    })),
            )
    }
}

impl TableDelegate for PensionersTable {
    fn columns_count(&self, _: &App) -> usize {
        6
    }

    fn rows_count(&self, _: &App) -> usize {
        self.rows.len()
    }

    fn column(&self, index: usize, _: &App) -> Column {
        let (key, title, width) = [
            ("name", "Nombre completo", 270.),
            ("phone", "Celular", 130.),
            ("active", "Estado", 115.),
            ("fingerprint", "Huella", 130.),
            ("balance", "Saldo", 145.),
            ("actions", "Acciones", 160.),
        ][index];
        let column = Column::new(key, title).width(px(width));
        if index < 4 { column.sortable() } else { column }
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
        let pensioner = &self.rows[row];
        let palette = cx.dylan_theme().palette;
        match column {
            0 => {
                let subtitle = if pensioner.dni.is_empty() {
                    pensioner.code()
                } else {
                    format!("{} · DNI {}", pensioner.code(), pensioner.dni)
                };
                h_flex()
                    .items_center()
                    .gap(Spacing::SM)
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_shrink_0()
                            .size(px(30.0))
                            .rounded(Radii::FULL)
                            .bg(palette.neutral.tint)
                            .border_1()
                            .border_color(palette.neutral.border)
                            .child(
                                Label::new(pensioner_initials(&pensioner.full_name))
                                    .text_size(Typography::XS)
                                    .font_bold()
                                    .text_color(palette.neutral.foreground),
                            ),
                    )
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(
                                Label::new(pensioner.full_name.clone())
                                    .text_size(Typography::SM)
                                    .font_semibold()
                                    .text_color(palette.foreground)
                                    .truncate(),
                            )
                            .child(
                                Label::new(subtitle)
                                    .text_size(Typography::XS)
                                    .text_color(palette.muted_foreground)
                                    .truncate(),
                            ),
                    )
                    .into_any_element()
            }
            1 => Label::new(pensioner.phone.as_deref().unwrap_or("—").to_owned())
                .text_size(Typography::SM)
                .text_color(if pensioner.phone.is_some() {
                    palette.foreground
                } else {
                    palette.muted_foreground
                })
                .into_any_element(),
            2 => account_status(pensioner).into_any_element(),
            3 => fingerprint_status(pensioner).into_any_element(),
            4 => self.balance_cell(pensioner, cx).into_any_element(),
            _ => self.actions(pensioner).into_any_element(),
        }
    }

    fn render_empty(
        &mut self,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        h_flex().size_full().justify_center().child(
            Label::new("No se encontraron pensionistas.")
                .text_color(cx.dylan_theme().palette.muted_foreground),
        )
    }

    fn cell_label(&self, row: usize, column: usize, _: &App) -> Option<SharedString> {
        let pensioner = self.rows.get(row)?;
        let text = match column {
            0 => format!("{} ({})", pensioner.full_name, pensioner.code()),
            1 => pensioner.phone.clone().unwrap_or_default(),
            2 => if pensioner.active {
                "Activo"
            } else {
                "Inactivo"
            }
            .to_owned(),
            3 => if pensioner.fingerprint_enrolled {
                "Huella registrada"
            } else {
                "Huella pendiente"
            }
            .to_owned(),
            _ => return None,
        };
        Some(text.into())
    }
}
