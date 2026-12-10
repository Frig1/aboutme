const root = document.documentElement;
const themeToggles = [...document.querySelectorAll("[data-theme-toggle]")];
const modes = ["system", "light", "dark"];

function applyTheme(mode) {
  themeToggles.forEach((toggle) => {
    toggle.dataset.mode = mode;
    const label = `Theme: ${mode === "system" ? "match device" : mode}`;
    toggle.setAttribute("aria-label", label);
    toggle.querySelector("[data-tooltip]").textContent = label;
  });

  if (mode === "system") {
    delete root.dataset.theme;
    localStorage.removeItem("theme");
  } else {
    root.dataset.theme = mode;
    localStorage.setItem("theme", mode);
  }
}

applyTheme(localStorage.getItem("theme") || "system");
themeToggles.forEach((toggle) =>
  toggle.addEventListener("click", () => {
    const next = modes[(modes.indexOf(toggle.dataset.mode) + 1) % modes.length];
    applyTheme(next);
  }),
);

let revealObserver;
let sectionObserver;

function activateNavigation(section) {
  const links = [...document.querySelectorAll("[data-nav-link]")];
  const index = links.findIndex((link) => link.dataset.section === section);
  if (index < 0) return;
  links.forEach((link, linkIndex) => (link.dataset.active = linkIndex === index));
  document.querySelector("[data-nav-indicator]").style.transform = `translateY(${index * 40}px)`;
}

function updateClock() {
  const time = new Intl.DateTimeFormat("en-GB", {
    timeZone: "Europe/Rome",
    hour: "2-digit",
    minute: "2-digit",
  }).format(new Date());
  document.querySelectorAll("[data-time]").forEach((element) => (element.textContent = time));
}
updateClock();
setInterval(updateClock, 30_000);

function initMain(focus = false) {
  revealObserver?.disconnect();
  sectionObserver?.disconnect();

  revealObserver = new IntersectionObserver(
    (entries) => entries.forEach((entry) => entry.isIntersecting && (entry.target.dataset.visible = "true")),
    { threshold: 0.16 },
  );
  document.querySelectorAll("#main [data-reveal]").forEach((element) => revealObserver.observe(element));
  document.querySelectorAll("[data-year]").forEach((element) => (element.textContent = new Date().getFullYear()));
  updateClock();

  if (location.pathname.startsWith("/admin/")) {
    activateNavigation("admin");
  } else if (location.pathname.startsWith("/quotes")) {
    activateNavigation("quotes");
  } else {
    const section = location.hash.slice(1) || "home";
    if (!location.hash) {
      document.documentElement.scrollTop = 0;
      document.body.scrollTop = 0;
    }
    activateNavigation(section);
    sectionObserver = new IntersectionObserver(
      (entries) => {
        const current = entries.find((entry) => entry.isIntersecting);
        if (current) activateNavigation(current.target.id);
      },
      { rootMargin: "-35% 0px -55%", threshold: 0 },
    );
    document.querySelectorAll("#main > section[id]").forEach((section) => sectionObserver.observe(section));
    if (location.hash) {
      requestAnimationFrame(() => {
        document.querySelector(location.hash)?.scrollIntoView();
        activateNavigation(section);
      });
    }
  }

  initQuoteDashboard();
  initQuoteForm();

  if (focus) document.querySelector("#main")?.focus({ preventScroll: true });
}

function money(value) {
  return `€ ${value.toLocaleString("it-IT", { minimumFractionDigits: 2, maximumFractionDigits: 2 })}`;
}

function billingSuffix(months) {
  if (months === 1) return "/m";
  if (months === 12) return "/y";
  if (months % 12 === 0) return `/${months / 12}y`;
  return `/${months}m`;
}

function hourly(price, minimum, maximum) {
  if (!Number.isFinite(price) || !Number.isFinite(minimum) || minimum <= 0) return "—";
  const upper = price / minimum;
  if (!Number.isFinite(maximum) || maximum <= 0 || maximum === minimum) return `${money(upper)}/h`;
  if (maximum < minimum) return "—";
  return `${money(price / maximum)}–${money(upper)}/h`;
}

function initQuoteDashboard() {
  document.querySelectorAll("[data-rate-total]").forEach((row) => {
    const maximum = row.dataset.max ? Number(row.dataset.max) : NaN;
    row.querySelector("[data-rate-output]").textContent = hourly(
      Number(row.dataset.price),
      Number(row.dataset.min),
      maximum,
    );
  });
}

const initializedQuoteForms = new WeakSet();

function initQuoteForm() {
  const form = document.querySelector("[data-quote-form]");
  if (!form || initializedQuoteForms.has(form)) return;
  initializedQuoteForms.add(form);
  const sections = form.querySelector("[data-sections]");
  const template = document.querySelector("[data-section-template]");
  const depositKind = form.elements.deposit_kind;
  const depositValue = form.elements.deposit_value;
  const depositRounding = form.elements.deposit_rounding;
  const depositValueLabel = form.querySelector("[data-deposit-value-label]");
  const depositAmount = form.querySelector("[data-deposit-amount]");
  const depositSummary = form.querySelector("[data-deposit-summary]");
  const depositFeedback = form.querySelector("[data-deposit-feedback]");
  const recipient = form.elements.recipient;
  if (recipient) {
    const visibility = form.elements.is_visible;
    const hint = form.querySelector("[data-recipient-hint]");
    const preview = form.querySelector("#recipient-preview");
    let lookupTimer;

    function updateRecipient(lookup) {
      const value = recipient.value.trim();
      const linked = /^[0-9]{17,20}$/.test(value) && BigInt(value) <= 18446744073709551615n;
      visibility.disabled = !linked;
      hint.hidden = linked;
      hint.textContent = value ? hint.dataset.nameMessage : hint.dataset.emptyMessage;
      preview.hidden = !linked;

      if (lookup) {
        clearTimeout(lookupTimer);
        recipient.dispatchEvent(new Event("htmx:abort"));
        preview.replaceChildren();
        if (linked) {
          lookupTimer = setTimeout(() => recipient.dispatchEvent(new Event("recipient-lookup")), 300);
        }
      }
    }

    recipient.addEventListener("input", () => updateRecipient(true));
    updateRecipient(false);
  }

  function update() {
    const rows = [...sections.querySelectorAll("[data-quote-section]")];
    let totalPrice = 0;
    const recurringTotals = new Map();
    let hourlyPrice = 0;
    let totalMinimum = 0;
    let totalMaximum = 0;
    let hasEveryMaximum = true;

    rows.forEach((row, index) => {
      row.querySelector("[data-section-number]").textContent = index + 1;
      row.querySelectorAll("[name]").forEach((input) => {
        input.name = input.name.replace(/sections\.(?:\d+|__INDEX__)/, `sections.${index}`);
      });
      row.querySelector("[data-move-up]").disabled = index === 0;
      row.querySelector("[data-move-down]").disabled = index === rows.length - 1;
      row.querySelector("[data-remove-section]").disabled = rows.length === 1;

      const price = Number(row.querySelector("[data-price-euros]").value);
      const minimumInput = row.querySelector("[data-min-hours]").value;
      const minimum = Number(minimumInput);
      const maximumInput = row.querySelector("[data-max-hours]").value;
      const maximum = maximumInput === "" ? NaN : Number(maximumInput);
      const months = Number(row.querySelector("[data-billing-months]")?.value);
      if (Number.isInteger(months) && months > 0) {
        row.querySelector("[data-section-rate]").textContent = "";
        if (Number.isFinite(price)) recurringTotals.set(months, (recurringTotals.get(months) ?? 0) + price);
        return;
      }
      const fixedPrice = minimumInput !== "" && minimum === 0 && (maximumInput === "" || maximum === 0);
      row.querySelector("[data-section-rate]").textContent = fixedPrice ? "" : hourly(price, minimum, maximum);
      if (Number.isFinite(price)) totalPrice += price;
      if (fixedPrice) return;
      if (Number.isFinite(price)) hourlyPrice += price;
      if (Number.isFinite(minimum)) totalMinimum += minimum;
      if (Number.isFinite(maximum)) totalMaximum += maximum;
      else hasEveryMaximum = false;
    });

    const recurringOutput = form.querySelector("[data-recurring-totals]");
    if (recurringOutput) {
      recurringOutput.textContent = Array.from(recurringTotals)
        .sort(([a], [b]) => a - b)
        .map(([months, price]) => `${money(price)}${billingSuffix(months)}`)
        .join("\n");
    }
    const hasDeposit = depositKind.value !== "";
    const isPercent = depositKind.value === "percent";
    depositValue.disabled = !hasDeposit;
    depositValue.required = hasDeposit;
    depositValue.max = isPercent ? "100" : "";
    depositRounding.disabled = !hasDeposit;
    depositValueLabel.textContent = isPercent ? "Value (%)" : hasDeposit ? "Value (€)" : "Value";
    let amount = NaN;
    const canCalculate = hasDeposit && depositValue.validity.valid;
    if (canCalculate) {
      const value = depositValue.valueAsNumber;
      const amountCents = isPercent ? totalPrice * value : value * 100;
      const incrementCents = Number(depositRounding.value) * 100;
      const roundedCents = incrementCents
        ? Math.round(amountCents / incrementCents) * incrementCents
        : amountCents;
      amount = roundedCents / 100;
    }
    const showDeposit = amount > 0 && amount <= totalPrice;
    depositSummary.hidden = !showDeposit;
    depositAmount.textContent = showDeposit ? money(amount) : "";
    const showDepositFeedback = canCalculate && !showDeposit;
    depositFeedback.hidden = !showDepositFeedback;
    depositFeedback.textContent = showDepositFeedback
      ? "The deposit after rounding must be positive and within the one-time total."
      : "";

    form.querySelector("[data-total-price]").textContent = money(totalPrice);
    form.querySelector("[data-total-rate]").textContent = totalMinimum || totalMaximum
      ? hourly(hourlyPrice, totalMinimum, hasEveryMaximum ? totalMaximum : NaN)
      : "";
  }

  form.addEventListener("input", update);
  form.addEventListener("submit", update);
  form.addEventListener("click", (event) => {
    const button = event.target.closest("button");
    if (!button) return;
    const row = button.closest("[data-quote-section]");
    if (button.matches("[data-add-section]")) {
      sections.append(template.content.cloneNode(true));
    } else if (button.matches("[data-remove-section]") && sections.children.length > 1) {
      row.remove();
    } else if (button.matches("[data-move-up]") && row.previousElementSibling) {
      sections.insertBefore(row, row.previousElementSibling);
    } else if (button.matches("[data-move-down]") && row.nextElementSibling) {
      sections.insertBefore(row.nextElementSibling, row);
    } else {
      return;
    }
    update();
  });
  update();
}

initMain();
document.addEventListener("htmx:after:swap", initQuoteForm);
document.addEventListener("htmx:after:history", initQuoteForm);
document.addEventListener("htmx:after:settle", (event) => {
  if (event.detail.newContent?.some((element) => element.id === "main")) initMain(true);
});
window.addEventListener("popstate", () => setTimeout(() => initMain(), 50));

document.querySelectorAll("[data-mobile-menu] a").forEach((link) =>
  link.addEventListener("click", () => link.closest("details").removeAttribute("open")),
);

document.addEventListener("click", (event) => {
  const button = event.target.closest("[popovertarget]");
  const popover = button?.popoverTargetElement;
  if (popover) {
    const rect = button.getBoundingClientRect();
    popover.style.top = `${rect.bottom + 4}px`;
    if (popover.dataset.popoverAlign === "end") {
      popover.style.right = `${Math.max(16, innerWidth - rect.right)}px`;
    } else {
      popover.style.left = `${Math.max(16, Math.min(rect.left, innerWidth - 192))}px`;
    }
  }

  event.target.closest("a[download]")?.closest("[popover]")?.hidePopover();
});
