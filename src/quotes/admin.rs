use diesel::{
    Connection, ExpressionMethods, NullableExpressionMethods, OptionalExtension, QueryDsl,
    RunQueryDsl, insert_into,
};
use serde::Serialize;

use crate::{
    auth::{self, Auth},
    schema::{quote_sections, quotes, users},
};

use super::{
    QuoteResult, RecurringTotal, date,
    form::{QuoteForm, QuoteFormSection, QuoteInput, SectionInput},
    has_estimate, quote_totals, reference, section_rows,
};

#[derive(Serialize)]
pub struct AdminQuoteListItem {
    pub id: String,
    pub discord_id: String,
    pub reference: String,
    pub title: String,
    pub recipient_name: String,
    pub recipient_avatar: Option<String>,
    pub recipient_initial: String,
    pub is_visible: bool,
    pub total_euros: i64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recurring_totals: Vec<RecurringTotal>,
    #[serde(skip)]
    pub hourly_euros: Option<i64>,
    pub min_hours: i32,
    pub max_hours: Option<i32>,
    pub updated_at: String,
}

pub struct RecipientView {
    pub discord_id: String,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub initial: String,
}

pub async fn list(auth: &Auth) -> QuoteResult<Vec<AdminQuoteListItem>> {
    let pool = auth.pool();
    tokio::task::spawn_blocking(move || -> QuoteResult<Vec<AdminQuoteListItem>> {
        let mut connection = auth::connection(&pool)?;
        connection.transaction(|connection| {
            let rows = quotes::table
                .left_join(users::table)
                .order((quotes::updated_at.desc(), quotes::id.desc()))
                .select((
                    quotes::id,
                    quotes::title,
                    quotes::description,
                    quotes::is_visible,
                    quotes::updated_at,
                    quotes::user_id,
                    users::display_name.nullable(),
                    quotes::recipient_name,
                    users::avatar_hash.nullable(),
                    quotes::deposit_percent,
                    quotes::deposit_cents,
                    quotes::deposit_rounding,
                ))
                .load::<(
                    String,
                    String,
                    String,
                    bool,
                    i64,
                    Option<String>,
                    Option<String>,
                    Option<String>,
                    Option<String>,
                    Option<i32>,
                    Option<i64>,
                    Option<i32>,
                )>(connection)?;

            let mut items = Vec::with_capacity(rows.len());
            // ponytail: one tiny query per quote; group in SQL only if the dashboard grows large.
            for (
                id,
                title,
                description,
                is_visible,
                updated_at,
                discord_id,
                display_name,
                recipient_name,
                avatar_hash,
                deposit_percent,
                deposit_cents,
                deposit_rounding,
            ) in rows
            {
                let sections = section_rows(connection, &id)?;
                let discord_id = discord_id.unwrap_or_default();
                let name = recipient_name.clone().or(display_name).unwrap_or_default();
                let (one_time, recurring_totals) = quote_totals(&sections)?;
                let timed_sections = sections
                    .iter()
                    .filter(|row| row.5.is_none() && has_estimate(row.2, row.3));
                let hourly_euros = timed_sections
                    .clone()
                    .map(|row| row.4 / 100)
                    .reduce(|total, price| total + price);
                items.push(AdminQuoteListItem {
                    reference: reference(
                        &id,
                        &discord_id,
                        recipient_name.as_deref(),
                        &title,
                        &description,
                        &sections,
                        (deposit_percent, deposit_cents, deposit_rounding),
                    )?,
                    recipient_avatar: avatar_hash.map(|hash| avatar_url(&discord_id, &hash)),
                    recipient_initial: initial(&name),
                    recipient_name: name,
                    discord_id,
                    id,
                    title,
                    is_visible,
                    total_euros: one_time / 100,
                    recurring_totals,
                    hourly_euros,
                    min_hours: timed_sections.clone().map(|row| row.2 / 60).sum(),
                    max_hours: timed_sections
                        .map(|row| row.3.map(|value| value / 60))
                        .sum(),
                    updated_at: date(updated_at),
                });
            }
            Ok(items)
        })
    })
    .await?
}

pub async fn edit_form(auth: &Auth, quote_id: String) -> QuoteResult<Option<QuoteForm>> {
    let pool = auth.pool();
    tokio::task::spawn_blocking(move || -> QuoteResult<Option<QuoteForm>> {
        let mut connection = auth::connection(&pool)?;
        let quote = quotes::table
            .filter(quotes::id.eq(&quote_id))
            .select((
                quotes::user_id,
                quotes::recipient_name,
                quotes::title,
                quotes::description,
                quotes::is_visible,
                quotes::deposit_percent,
                quotes::deposit_cents,
                quotes::deposit_rounding,
            ))
            .first::<(
                Option<String>,
                Option<String>,
                String,
                String,
                bool,
                Option<i32>,
                Option<i64>,
                Option<i32>,
            )>(&mut connection)
            .optional()?;
        let Some((
            discord_id,
            recipient_name,
            title,
            description,
            is_visible,
            deposit_percent,
            deposit_cents,
            deposit_rounding,
        )) = quote
        else {
            return Ok(None);
        };
        let sections = section_rows(&mut connection, &quote_id)?
            .into_iter()
            .map(
                |(title, description, minimum, maximum, price_cents, billing_months)| {
                    QuoteFormSection {
                        title,
                        description,
                        min_hours: hours(minimum),
                        max_hours: maximum.map(hours).unwrap_or_default(),
                        price_euros: (price_cents / 100).to_string(),
                        billing_months: billing_months
                            .map(|value| value.to_string())
                            .unwrap_or_default(),
                    }
                },
            )
            .collect();
        Ok(Some(QuoteForm {
            id: Some(quote_id),
            discord_id: discord_id.unwrap_or_default(),
            recipient_name,
            title,
            description,
            is_visible,
            deposit_kind: match (deposit_percent, deposit_cents) {
                (Some(_), _) => "percent",
                (_, Some(_)) => "fixed",
                _ => "",
            }
            .into(),
            deposit_value: deposit_percent
                .map(|percent| percent.to_string())
                .or_else(|| deposit_cents.map(|cents| (cents / 100).to_string()))
                .unwrap_or_default(),
            deposit_rounding: deposit_rounding
                .map(|value| value.to_string())
                .unwrap_or_default(),
            sections,
            error: None,
        }))
    })
    .await?
}

pub async fn save(auth: &Auth, mut form: QuoteForm) -> QuoteResult<Result<String, QuoteForm>> {
    let input = match form.validate() {
        Ok(input) => input,
        Err(()) => return Ok(Err(form)),
    };
    let quote_id = form.id.clone();
    let pool = auth.pool();
    let result = tokio::task::spawn_blocking(move || -> QuoteResult<Option<String>> {
        let mut connection = auth::connection(&pool)?;
        connection
            .transaction::<_, diesel::result::Error, _>(|connection| {
                let timestamp = auth::now();
                if let Some(discord_id) = &input.discord_id {
                    insert_into(users::table)
                        .values((
                            users::discord_id.eq(discord_id),
                            users::display_name.eq(discord_id),
                            users::avatar_hash.eq(Option::<String>::None),
                            users::created_at.eq(timestamp),
                        ))
                        .on_conflict(users::discord_id)
                        .do_nothing()
                        .execute(connection)?;
                }

                let id = match quote_id {
                    Some(id) => update_quote(connection, &id, &input, timestamp)?.then_some(id),
                    None => Some(
                        insert_into(quotes::table)
                            .values((
                                quotes::user_id.eq(input.discord_id.as_deref()),
                                quotes::recipient_name.eq(input
                                    .recipient_name
                                    .as_deref()
                                    .filter(|name| !name.trim().is_empty())),
                                quotes::title.eq(&input.title),
                                quotes::description.eq(&input.description),
                                quotes::is_visible.eq(input.is_visible),
                                quotes::deposit_percent.eq(input.deposit_percent),
                                quotes::deposit_cents.eq(input.deposit_cents),
                                quotes::deposit_rounding.eq(input.deposit_rounding),
                                quotes::created_at.eq(timestamp),
                                quotes::updated_at.eq(timestamp),
                            ))
                            .returning(quotes::id)
                            .get_result(connection)?,
                    ),
                };
                let Some(id) = id else { return Ok(None) };
                insert_sections(connection, &id, &input.sections)?;
                Ok(Some(id))
            })
            .map_err(Into::into)
    })
    .await??;

    Ok(match result {
        Some(id) => Ok(id),
        None => {
            form.error = Some("This quote no longer exists.".into());
            Err(form)
        }
    })
}

pub async fn toggle_visibility(auth: &Auth, quote_id: String) -> QuoteResult<bool> {
    let pool = auth.pool();
    tokio::task::spawn_blocking(move || -> QuoteResult<bool> {
        let mut connection = auth::connection(&pool)?;
        let visible = quotes::table
            .find(&quote_id)
            .select(quotes::is_visible)
            .first::<bool>(&mut connection)
            .optional()?;
        match visible {
            Some(visible) => diesel::update(
                quotes::table
                    .find(quote_id)
                    .filter(quotes::user_id.is_not_null()),
            )
            .set((
                quotes::is_visible.eq(!visible),
                quotes::updated_at.eq(auth::now()),
            ))
            .execute(&mut connection)
            .map(|changed| changed > 0)
            .map_err(Into::into),
            None => Ok(false),
        }
    })
    .await?
}

pub async fn delete(auth: &Auth, quote_id: String) -> QuoteResult<bool> {
    let pool = auth.pool();
    tokio::task::spawn_blocking(move || -> QuoteResult<bool> {
        let mut connection = auth::connection(&pool)?;
        Ok(diesel::delete(quotes::table.find(quote_id)).execute(&mut connection)? > 0)
    })
    .await?
}

pub async fn recipient(auth: &Auth, discord_id: String) -> QuoteResult<RecipientView> {
    let pool = auth.pool();
    tokio::task::spawn_blocking(move || -> QuoteResult<RecipientView> {
        let mut connection = auth::connection(&pool)?;
        let row = users::table
            .find(&discord_id)
            .select((users::display_name, users::avatar_hash))
            .first::<(String, Option<String>)>(&mut connection)
            .optional()?;
        let known = row.filter(|(name, _)| name != &discord_id);
        let display_name = known.as_ref().map(|row| row.0.clone());
        let avatar_url = known.and_then(|row| row.1.map(|hash| avatar_url(&discord_id, &hash)));
        Ok(RecipientView {
            initial: initial(display_name.as_deref().unwrap_or(&discord_id)),
            discord_id,
            display_name,
            avatar_url,
        })
    })
    .await?
}

fn update_quote(
    connection: &mut diesel::SqliteConnection,
    id: &str,
    input: &QuoteInput,
    timestamp: i64,
) -> Result<bool, diesel::result::Error> {
    let recipient_name = match &input.recipient_name {
        Some(name) => (!name.trim().is_empty()).then(|| name.clone()),
        None => quotes::table
            .find(id)
            .filter(quotes::user_id.eq(input.discord_id.as_deref()))
            .select(quotes::recipient_name)
            .first::<Option<String>>(connection)
            .optional()?
            .flatten(),
    };
    let changed = diesel::update(quotes::table.find(id))
        .set((
            quotes::user_id.eq(input.discord_id.as_deref()),
            quotes::recipient_name.eq(recipient_name),
            quotes::title.eq(&input.title),
            quotes::description.eq(&input.description),
            quotes::is_visible.eq(input.is_visible),
            quotes::deposit_percent.eq(input.deposit_percent),
            quotes::deposit_cents.eq(input.deposit_cents),
            quotes::deposit_rounding.eq(input.deposit_rounding),
            quotes::updated_at.eq(timestamp),
        ))
        .execute(connection)?;
    if changed > 0 {
        diesel::delete(quote_sections::table.filter(quote_sections::quote_id.eq(id)))
            .execute(connection)?;
    }
    Ok(changed > 0)
}

fn insert_sections(
    connection: &mut diesel::SqliteConnection,
    quote_id: &str,
    sections: &[SectionInput],
) -> Result<(), diesel::result::Error> {
    for (position, section) in sections.iter().enumerate() {
        insert_into(quote_sections::table)
            .values((
                quote_sections::quote_id.eq(quote_id),
                quote_sections::position.eq(position as i32),
                quote_sections::title.eq(&section.title),
                quote_sections::description.eq(&section.description),
                quote_sections::estimate_min_minutes.eq(section.min_minutes),
                quote_sections::estimate_max_minutes.eq(section.max_minutes),
                quote_sections::price_cents.eq(section.price_cents),
                quote_sections::billing_months.eq(section.billing_months),
            ))
            .execute(connection)?;
    }
    Ok(())
}

fn initial(name: &str) -> String {
    name.chars().next().unwrap_or('?').to_uppercase().collect()
}

fn avatar_url(discord_id: &str, hash: &str) -> String {
    format!("https://cdn.discordapp.com/avatars/{discord_id}/{hash}.webp?size=64")
}

fn hours(minutes: i32) -> String {
    if minutes % 60 == 0 {
        (minutes / 60).to_string()
    } else {
        format!("{:.2}", minutes as f64 / 60.0)
            .trim_end_matches('0')
            .to_string()
    }
}
