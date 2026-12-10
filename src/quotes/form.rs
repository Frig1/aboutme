use super::deposit_amount;

use std::collections::{BTreeSet, HashMap};

pub struct QuoteForm {
    pub id: Option<String>,
    pub discord_id: String,
    pub recipient_name: Option<String>,
    pub title: String,
    pub description: String,
    pub is_visible: bool,
    pub deposit_kind: String,
    pub deposit_value: String,
    pub deposit_rounding: String,
    pub sections: Vec<QuoteFormSection>,
    pub error: Option<String>,
}

pub struct QuoteFormSection {
    pub title: String,
    pub description: String,
    pub min_hours: String,
    pub max_hours: String,
    pub price_euros: String,
    pub billing_months: String,
}

pub(super) struct QuoteInput {
    pub discord_id: Option<String>,
    pub recipient_name: Option<String>,
    pub title: String,
    pub description: String,
    pub is_visible: bool,
    pub deposit_percent: Option<i32>,
    pub deposit_cents: Option<i64>,
    pub deposit_rounding: Option<i32>,
    pub sections: Vec<SectionInput>,
}

pub(super) struct SectionInput {
    pub title: String,
    pub description: String,
    pub min_minutes: i32,
    pub max_minutes: Option<i32>,
    pub price_cents: i64,
    pub billing_months: Option<i32>,
}

impl QuoteForm {
    pub fn empty() -> Self {
        Self {
            id: None,
            discord_id: String::new(),
            recipient_name: None,
            title: String::new(),
            description: String::new(),
            is_visible: false,
            deposit_kind: String::new(),
            deposit_value: String::new(),
            deposit_rounding: String::new(),
            sections: vec![QuoteFormSection::empty()],
            error: None,
        }
    }

    pub(crate) fn recipient_input(&self) -> &str {
        if self.discord_id.is_empty() {
            self.recipient_name.as_deref().unwrap_or_default()
        } else {
            &self.discord_id
        }
    }

    pub fn from_fields(fields: &HashMap<String, String>, id: Option<String>) -> Self {
        let indexes = fields
            .keys()
            .filter_map(|key| key.strip_prefix("sections."))
            .filter_map(|key| key.split_once('.'))
            .filter_map(|(index, _)| index.parse().ok())
            .collect::<BTreeSet<usize>>();
        let sections = indexes
            .into_iter()
            .map(|index| QuoteFormSection {
                title: field(fields, &format!("sections.{index}.title")),
                description: field(fields, &format!("sections.{index}.description")),
                min_hours: field(fields, &format!("sections.{index}.min_hours")),
                max_hours: field(fields, &format!("sections.{index}.max_hours")),
                price_euros: field(fields, &format!("sections.{index}.price_euros")),
                billing_months: field(fields, &format!("sections.{index}.billing_months")),
            })
            .collect();

        let (discord_id, recipient_name) = match fields.get("recipient") {
            Some(recipient) => split_recipient(recipient.clone()),
            None => (
                field(fields, "discord_id"),
                fields.get("recipient_name").cloned(),
            ),
        };

        Self {
            id,
            discord_id,
            recipient_name,
            title: field(fields, "title"),
            description: field(fields, "description"),
            is_visible: fields.contains_key("is_visible"),
            deposit_kind: field(fields, "deposit_kind"),
            deposit_value: field(fields, "deposit_value"),
            deposit_rounding: field(fields, "deposit_rounding"),
            sections,
            error: None,
        }
    }

    pub(super) fn validate(&mut self) -> Result<QuoteInput, ()> {
        let discord_id = self.discord_id.trim();
        if !discord_id.is_empty() && !is_discord_id(discord_id) {
            return self.invalid("Enter a valid Discord ID.");
        }
        let recipient_name = self.recipient_name.as_deref();
        if discord_id.is_empty() && recipient_name.is_none_or(|name| name.trim().is_empty()) {
            return self.invalid("Enter a recipient name or Discord ID.");
        }
        if recipient_name
            .is_some_and(|name| name.chars().count() > 120 || name.chars().any(char::is_control))
        {
            return self.invalid("Enter a recipient name on one line, up to 120 characters.");
        }
        if self.title.trim().is_empty() || self.description.trim().is_empty() {
            return self.invalid("Title and description are required.");
        }
        if self.sections.is_empty() {
            return self.invalid("Add at least one section.");
        }

        let mut sections = Vec::with_capacity(self.sections.len());
        for section in &self.sections {
            let minimum = non_negative_i32(&section.min_hours);
            let maximum = optional_i32(&section.max_hours);
            let price = non_negative_i64(&section.price_euros);
            if section.title.trim().is_empty()
                || section.description.trim().is_empty()
                || minimum.is_none()
                || maximum.is_none()
                || maximum
                    .flatten()
                    .is_some_and(|value| value < minimum.unwrap_or(0))
                || price.is_none()
            {
                return self.invalid(
                    "Complete every section with valid whole hours and a non-negative price.",
                );
            }
            let Some(min_minutes) = minimum.and_then(|value| value.checked_mul(60)) else {
                return self.invalid("The minimum estimate is too large.");
            };
            let max_minutes = match maximum.flatten() {
                Some(value) => match value.checked_mul(60) {
                    Some(value) => Some(value),
                    None => return self.invalid("The maximum estimate is too large."),
                },
                None => None,
            };
            let Some(price_cents) = price.and_then(|value| value.checked_mul(100)) else {
                return self.invalid("The price is too large.");
            };
            let Some(billing_months) =
                optional_i32(&section.billing_months).filter(|value| *value != Some(0))
            else {
                return self.invalid("Enter a positive number of months for recurring prices.");
            };
            sections.push(SectionInput {
                title: section.title.trim().into(),
                description: section.description.trim().into(),
                min_minutes,
                max_minutes,
                price_cents,
                billing_months,
            });
        }

        let value = self.deposit_value.trim();
        let (deposit_percent, deposit_cents) = match self.deposit_kind.as_str() {
            "" => (None, None),
            "percent" => match value.parse().ok().filter(|value| (1..=100).contains(value)) {
                Some(percent) => (Some(percent), None),
                None => return self.invalid("Enter a deposit percentage from 1 to 100."),
            },
            "fixed" => match non_negative_i64(value)
                .filter(|value| *value > 0)
                .and_then(|value| value.checked_mul(100))
            {
                Some(cents) => (None, Some(cents)),
                None => return self.invalid("Enter a positive deposit in whole euros."),
            },
            _ => return self.invalid("Choose one deposit type."),
        };
        let deposit_rounding = if self.deposit_kind.is_empty() || self.deposit_rounding.is_empty() {
            None
        } else {
            match self
                .deposit_rounding
                .parse()
                .ok()
                .filter(|value| [1, 5, 10, 50, 100, 1000].contains(value))
            {
                Some(value) => Some(value),
                None => return self.invalid("Choose a valid deposit rounding increment."),
            }
        };
        if !self.deposit_kind.is_empty() {
            let one_time_total = sections
                .iter()
                .filter(|section| section.billing_months.is_none())
                .try_fold(0i64, |total, section| {
                    total.checked_add(section.price_cents)
                });
            let Some(total) = one_time_total else {
                return self.invalid("The one-time total is too large.");
            };
            let amount = deposit_amount(total, deposit_percent, deposit_cents, deposit_rounding);
            if amount.is_none_or(|amount| amount <= 0 || amount > i128::from(total)) {
                return self.invalid(
                    "The deposit after rounding must be positive and within the one-time total.",
                );
            }
        }

        Ok(QuoteInput {
            deposit_percent,
            deposit_cents,
            deposit_rounding,
            discord_id: (!discord_id.is_empty()).then(|| discord_id.to_owned()),
            recipient_name: recipient_name.map(str::to_owned),
            title: self.title.trim().into(),
            description: self.description.trim().into(),
            is_visible: self.is_visible && !discord_id.is_empty(),
            sections,
        })
    }

    fn invalid<T>(&mut self, message: &str) -> Result<T, ()> {
        self.error = Some(message.into());
        Err(())
    }
}

impl QuoteFormSection {
    pub(super) fn empty() -> Self {
        Self {
            title: String::new(),
            description: String::new(),
            min_hours: String::new(),
            max_hours: String::new(),
            price_euros: String::new(),
            billing_months: String::new(),
        }
    }
}

pub(crate) fn split_recipient(recipient: String) -> (String, Option<String>) {
    if is_discord_id(recipient.trim()) {
        (recipient.trim().to_owned(), None)
    } else {
        (String::new(), Some(recipient))
    }
}

pub(crate) fn is_discord_id(value: &str) -> bool {
    (17..=20).contains(&value.len())
        && value.bytes().all(|byte| byte.is_ascii_digit())
        && value.parse::<u64>().is_ok()
}

fn field(fields: &HashMap<String, String>, name: &str) -> String {
    fields.get(name).cloned().unwrap_or_default()
}

fn non_negative_i32(value: &str) -> Option<i32> {
    value.parse().ok().filter(|value| *value >= 0)
}

fn optional_i32(value: &str) -> Option<Option<i32>> {
    if value.trim().is_empty() {
        Some(None)
    } else {
        non_negative_i32(value).map(Some)
    }
}

fn non_negative_i64(value: &str) -> Option<i64> {
    value.parse().ok().filter(|value| *value >= 0)
}
