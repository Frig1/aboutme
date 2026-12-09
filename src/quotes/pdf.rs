use genpdfi::{
    Alignment, Context, Document, Element, Mm, PaperSize, Position, RenderResult,
    SimplePageDecorator, Size,
    elements::{Break, LinearLayout, Paragraph, TableLayout},
    error::Error,
    fonts::{FontData, FontFamily},
    render::{Area, Renderer},
    style::{Color, LineStyle, Style},
};

use serde::Deserialize;

use super::QuoteDocument;

const INK: Color = Color::Rgb(23, 23, 22);
const MUTED: Color = Color::Rgb(107, 106, 101);
const LINE: Color = Color::Rgb(217, 216, 212);
const ACCENT: Color = Color::Rgb(89, 107, 255);
const PAGE_MARGIN: i32 = 16;

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum PdfLanguage {
    #[default]
    En,
    It,
}

impl PdfLanguage {
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::It => "it",
        }
    }

    fn labels(self) -> PdfLabels {
        match self {
            Self::En => PdfLabels {
                quote: "QUOTE",
                recipient: "Recipient",
                created: "Created",
                updated: "Updated",
                scope: "Scope of work",
                estimate_amount: "Estimate · Amount",
                amount: "Amount",
                total: "Quote total",
                from: "from",
            },
            Self::It => PdfLabels {
                quote: "PREVENTIVO",
                recipient: "Destinatario",
                created: "Creato il",
                updated: "Aggiornato il",
                scope: "Attività previste",
                estimate_amount: "Stima · Importo",
                amount: "Importo",
                total: "Totale preventivo",
                from: "da",
            },
        }
    }
}

struct PdfLabels {
    quote: &'static str,
    recipient: &'static str,
    created: &'static str,
    updated: &'static str,
    scope: &'static str,
    estimate_amount: &'static str,
    amount: &'static str,
    total: &'static str,
    from: &'static str,
}

pub(crate) fn render_pdf(quote: QuoteDocument, language: PdfLanguage) -> Result<Vec<u8>, Error> {
    let labels = language.labels();
    let mut document = Document::new(font_family(
        include_bytes!("fonts/Geist-Regular.ttf"),
        include_bytes!("fonts/Geist-Medium.ttf"),
    )?);
    let mono_bytes = include_bytes!("fonts/GeistMono-Regular.ttf");
    let mono = document.add_font_family(font_family(mono_bytes, mono_bytes)?);
    let label = Style::from(mono).with_font_size(9).with_color(MUTED);
    let body = Style::from(INK).with_font_size(11);
    let muted = body.with_color(MUTED);
    let heading = Style::from(INK).with_font_size(16).bold();

    document.set_title(format!("{} — {}", quote.reference, quote.title));
    document.set_paper_size(PaperSize::A4);
    document.set_minimal_conformance();
    document.set_line_spacing(1.25);
    let mut pages = SimplePageDecorator::new();
    pages.set_margins(PAGE_MARGIN);
    document.set_page_decorator(pages);

    let logo_style = heading.with_font_size(15);
    let mut logo = Paragraph::default();
    logo.push_styled("Frig", logo_style);
    logo.push_styled(".", logo_style.with_color(ACCENT));
    let mut reference = LinearLayout::vertical();
    reference.push(right_aligned(labels.quote, label));
    reference.push(right_aligned(&quote.reference, label.with_color(INK)));
    let mut masthead = TableLayout::new(vec![2, 1]);
    masthead.row().element(logo).element(reference).push()?;
    document.push(masthead);

    document.push(Break::new(2_f32));
    document.push(paragraph(&quote.title, heading.with_font_size(30)));
    document.push(Break::new(0.5_f32));
    document.push(prose(&quote.description, muted));
    document.push(Rule(LINE));

    let mut metadata = TableLayout::new(vec![2, 1, 1]);
    let mut row = metadata.row();
    for (name, value) in [
        (labels.recipient, quote.recipient_name.as_str()),
        (labels.created, quote.created_at.as_str()),
        (labels.updated, quote.updated_at.as_str()),
    ] {
        let mut cell = LinearLayout::vertical();
        cell.push(paragraph(name, label));
        cell.push(paragraph(value, body));
        row.push_element(cell);
    }
    row.push()?;
    document.push(metadata);
    document.push(Rule(LINE));

    let mut scope = TableLayout::new(vec![3, 1]);
    scope
        .row()
        .element(paragraph(labels.scope, heading))
        .element(right_aligned(
            if quote.has_estimates() {
                labels.estimate_amount
            } else {
                labels.amount
            },
            label,
        ))
        .push()?;
    document.push(scope);

    for section in quote.sections {
        document.push(KeepTogether::new(move || {
            let mut content = LinearLayout::vertical();
            content.push(paragraph(&section.title, heading.with_font_size(13)));
            content.push(Break::new(0.35_f32));
            content.push(prose(&section.description, muted));

            let mut amount = LinearLayout::vertical();
            if let Some(estimate) = &section.estimate {
                amount.push(right_aligned(&estimate.format(labels.from), label));
            }
            amount.push(right_aligned(&section.price, body.bold()));

            let mut item = TableLayout::new(vec![1, 15, 5]);
            item.row()
                .element(paragraph(&section.number.to_string(), label))
                .element(content.padded((0, 4, 0, 0)))
                .element(amount)
                .push()?;
            let mut row = LinearLayout::vertical();
            row.push(Rule(LINE));
            row.push(item);
            Ok(row)
        }));
    }

    document.push(Rule(INK));
    let mut total = TableLayout::new(vec![1, 1]);
    total
        .row()
        .element(paragraph(labels.total, label))
        .element(right_aligned(&quote.total, heading.with_font_size(22)))
        .push()?;
    document.push(total);

    let mut pdf = Vec::new();
    document.render(&mut pdf)?;
    Ok(pdf)
}

fn font_family(regular: &[u8], medium: &[u8]) -> Result<FontFamily<FontData>, Error> {
    let regular = FontData::new(regular.to_vec(), None)?;
    let medium = FontData::new(medium.to_vec(), None)?;
    Ok(FontFamily {
        italic: regular.clone(),
        bold_italic: medium.clone(),
        regular,
        bold: medium,
    })
}

fn paragraph(text: &str, style: Style) -> Paragraph {
    let mut paragraph = Paragraph::default();
    let text = text.replace(char::is_whitespace, " ");
    for word in text.split_inclusive(' ') {
        // Styled runs give the PDF line wrapper break points inside long URLs or identifiers.
        let mut start = 0;
        for (index, (end, _)) in word.char_indices().enumerate() {
            if index > 0 && index % 14 == 0 {
                paragraph.push_styled(&word[start..end], style);
                start = end;
            }
        }
        paragraph.push_styled(&word[start..], style);
    }
    paragraph
}

fn right_aligned(text: &str, style: Style) -> Paragraph {
    let mut paragraph = paragraph(text, style);
    paragraph.set_alignment(Alignment::Right);
    paragraph
}

fn prose(text: &str, style: Style) -> LinearLayout {
    let mut layout = LinearLayout::vertical();
    for line in text.lines() {
        if line.trim().is_empty() {
            layout.push(Break::new(1_f32));
        } else {
            layout.push(paragraph(line, style));
        }
    }
    layout
}

struct KeepTogether<F> {
    build: F,
    layout: Option<LinearLayout>,
}

impl<F> KeepTogether<F> {
    fn new(build: F) -> Self {
        Self {
            build,
            layout: None,
        }
    }
}

impl<F: Fn() -> Result<LinearLayout, Error>> Element for KeepTogether<F> {
    fn render(
        &mut self,
        context: &Context,
        area: Area<'_>,
        style: Style,
    ) -> Result<RenderResult, Error> {
        if let Some(layout) = &mut self.layout {
            return layout.render(context, area, style);
        }

        let full_height = Size::from(PaperSize::A4).height - Mm::from(2 * PAGE_MARGIN);
        if area.size().height < full_height {
            // Let the same layout engine measure the row on a discarded page before drawing it.
            let scratch = Renderer::new(area.size(), "")?;
            let result = (self.build)().and_then(|mut row| {
                row.render(context, scratch.first_page().first_layer().area(), style)
            })?;
            if result.has_more || result.size.height > area.size().height {
                return Ok(RenderResult {
                    has_more: true,
                    ..RenderResult::default()
                });
            }
        }

        let mut layout = (self.build)()?;
        let result = layout.render(context, area, style)?;
        self.layout = Some(layout);
        Ok(result)
    }
}

struct Rule(Color);

impl Element for Rule {
    fn render(&mut self, _: &Context, area: Area<'_>, _: Style) -> Result<RenderResult, Error> {
        let size = Size::new(area.size().width, 8);
        if area.size().height < size.height {
            return Ok(RenderResult {
                has_more: true,
                ..RenderResult::default()
            });
        }
        area.draw_line(
            [Position::new(0, 4), Position::new(size.width, 4)],
            LineStyle::from(self.0).with_thickness(0.2),
        );
        Ok(RenderResult {
            size,
            has_more: false,
        })
    }
}
