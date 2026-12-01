#[cfg(test)]
use crate::state::store::{BREAKFAST_PRICE_CENTS, LUNCH_PRICE_CENTS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Meal {
    Breakfast,
    Lunch,
}

impl Meal {
    pub const ALL: [Self; 2] = [Self::Breakfast, Self::Lunch];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Breakfast => "Desayuno",
            Self::Lunch => "Almuerzo",
        }
    }

    #[cfg(test)]
    pub const fn economic_price(self) -> i64 {
        match self {
            Self::Breakfast => BREAKFAST_PRICE_CENTS,
            Self::Lunch => LUNCH_PRICE_CENTS,
        }
    }

    pub const fn for_hour(hour: u32) -> Self {
        match hour {
            0..=10 => Self::Breakfast,
            _ => Self::Lunch,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Menu {
    Economic,
    Special { unit_cents: i64 },
}

impl Menu {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Economic => "Económico",
            Self::Special { .. } => "Especial",
        }
    }

    #[cfg(test)]
    pub const fn unit_cents(self, meal: Meal) -> i64 {
        match self {
            Self::Economic => meal.economic_price(),
            Self::Special { unit_cents } => unit_cents,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumptionItem {
    pub meal: Meal,
    pub menu: Menu,
    pub dish_name: Option<String>,
    pub portions: u32,
}

impl ConsumptionItem {
    pub fn display_menu_label(&self) -> &str {
        self.dish_name
            .as_deref()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| self.menu.label())
    }
}

pub const EXCESS_PORTION_THRESHOLD: u32 = 2;
pub const EXCESS_PORTION_SURCHARGE_CENTS: i64 = 100;

pub fn excess_portion_surcharge_cents(total_portions: u32) -> Option<i64> {
    i64::from(total_portions.saturating_sub(EXCESS_PORTION_THRESHOLD))
        .checked_mul(EXCESS_PORTION_SURCHARGE_CENTS)
}

pub fn add_to_cart(cart: &mut Vec<ConsumptionItem>, item: ConsumptionItem) -> Option<()> {
    if let Some(line) = cart.iter_mut().find(|line| {
        line.meal == item.meal && line.menu == item.menu && line.dish_name == item.dish_name
    }) {
        line.portions = line.portions.checked_add(item.portions)?;
    } else {
        cart.push(item);
    }
    Some(())
}

pub fn parse_ticket_count(text: &str) -> Option<u32> {
    let text = text.trim();
    if !text.is_empty() && text.bytes().all(|digit| digit.is_ascii_digit()) {
        text.parse().ok()
    } else {
        None
    }
}
