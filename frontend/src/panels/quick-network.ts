/**
 * ARC Quick: the network panel (ADR-0016). Wi‑Fi, Bluetooth and airplane
 * mode switches, the connection, and the Wi‑Fi networks in range: join
 * (with a password for a new secured network), leave. A row opens in place
 * to show its actions; only one is open at a time.
 */
import type { NetworkState } from "@contracts/NetworkState";
import type { RadioSwitch } from "@contracts/RadioSwitch";
import type { WifiNetwork } from "@contracts/WifiNetwork";
import { h } from "../components/dom";
import { arc } from "../services/ipc";
import { quickGlyph } from "./quick-glyphs";
import { connectionLine, joinNeed, networkDetail, signalBars, validPassword } from "./quick-model";
import { type QuickView, failFlash, settingsLink, toggleTile } from "./quick-ui";

/** List refresh while open; every SCAN_EVERY-th read also asks for a scan. */
const REFRESH_MS = 3000;
const SCAN_EVERY = 4;
/** A new scan's results arrive a moment later. */
const AFTER_SCAN_MS = 1800;
/** Joining gives up after this. */
const JOIN_TIMEOUT_MS = 20_000;

interface Joining {
  ssid: string;
  since: number;
  /** ARC created the profile: forget it if joining fails. */
  created: boolean;
}

export function networkView(): QuickView {
  const wifi = toggleTile("Wi‑Fi", quickGlyph.wifi(4));
  const bluetooth = toggleTile("Bluetooth", quickGlyph.bluetooth());
  const airplane = toggleTile("Авиарежим", quickGlyph.airplane());
  const tiles = h("div", { class: "quick-row quick-tiles" }, wifi.el, bluetooth.el, airplane.el);

  const status = h("p", { class: "quick-row quick-status" });
  const listTitle = h("h2", { class: "quick-section-title" }, "Сети Wi‑Fi");
  const list = h("div", { class: "quick-list quick-networks", role: "list" });
  const note = h("div", { class: "quick-row quick-note" });
  const footer = settingsLink("Параметры сети", "network");
  const el = h("div", { class: "quick quick-network" }, tiles, status, listTitle, list, note, footer);

  let state: NetworkState | undefined;
  let expanded: string | null = null;
  let joining: Joining | null = null;
  let message: { ssid: string; text: string } | null = null;
  let timer: ReturnType<typeof setInterval> | undefined;
  let reads = 0;
  const rows = new Map<string, HTMLElement>();

  // ---- switches ----------------------------------------------------------

  function bindSwitch(tile: ReturnType<typeof toggleTile>, radio: RadioSwitch): void {
    tile.el.addEventListener("click", () => {
      const on = tile.el.getAttribute("aria-pressed") !== "true";
      tile.set(on); // optimistic
      tile.el.classList.add("is-busy");
      void arc
        .quickSetRadio(radio, on)
        .catch(() => {
          tile.set(!on);
          failFlash(tile.el);
        })
        .finally(() => {
          tile.el.classList.remove("is-busy");
          setTimeout(() => void refresh(false), 700);
        });
    });
  }
  bindSwitch(wifi, "wifi");
  bindSwitch(bluetooth, "bluetooth");
  bindSwitch(airplane, "airplane");

  // ---- networks ----------------------------------------------------------

  function noteFor(next: NetworkState): HTMLElement | null {
    if (!next.wifiPresent) return h("p", { class: "panel-note" }, "Wi‑Fi-адаптер не найден.");
    if (next.wifiOn === false) return h("p", { class: "panel-note" }, "Wi‑Fi выключен.");
    if (next.locationDenied) {
      const open = h("button", { class: "quick-button" }, "Открыть «Расположение»");
      open.addEventListener("click", () => void arc.quickOpenSettings("location").catch(() => failFlash(open)));
      return h(
        "div",
        { class: "quick-callout" },
        h("p", {}, "Windows показывает сети Wi‑Fi только приложениям с доступом к расположению."),
        open,
      );
    }
    if (next.networks.length === 0) return h("p", { class: "panel-note" }, "Поиск сетей…");
    return null;
  }

  function actions(network: WifiNetwork): HTMLElement {
    const box = h("div", { class: "quick-actions" });
    const busy = joining?.ssid === network.ssid;
    if (message?.ssid === network.ssid) box.append(h("p", { class: "quick-error", role: "alert" }, message.text));
    if (network.connected) {
      const leave = h("button", { class: "quick-button", type: "button" }, "Отключиться");
      leave.addEventListener("click", () => {
        leave.disabled = true;
        void arc
          .quickWifiDisconnect()
          .catch(() => failFlash(leave))
          .finally(() => setTimeout(() => void refresh(false), 600));
      });
      box.append(leave);
      return box;
    }
    const need = joinNeed(network);
    if (need === "settings") {
      const open = h("button", { class: "quick-button", type: "button" }, "Открыть параметры Wi‑Fi");
      open.addEventListener("click", () => void arc.quickOpenSettings("wifi").catch(() => failFlash(open)));
      box.append(open);
      return box;
    }
    const join = h("button", { class: "quick-button is-primary", type: "button" }, busy ? "Подключение…" : "Подключиться");
    join.disabled = busy;
    let password: HTMLInputElement | null = null;
    if (need === "password") {
      password = h("input", {
        class: "quick-input",
        type: "password",
        placeholder: "Пароль сети",
        autocomplete: "off",
        spellcheck: "false",
        "aria-label": `Пароль сети ${network.ssid}`,
      });
      password.disabled = busy;
      const reveal = h("button", { class: "quick-reveal", type: "button", "aria-label": "Показать пароль", "aria-pressed": "false" }, "Показать");
      reveal.addEventListener("click", () => {
        if (!password) return;
        const shown = password.type === "text";
        password.type = shown ? "password" : "text";
        reveal.setAttribute("aria-pressed", String(!shown));
        reveal.textContent = shown ? "Показать" : "Скрыть";
      });
      const sync = (): void => {
        join.disabled = busy || !validPassword(password?.value ?? "");
      };
      password.addEventListener("input", sync);
      password.addEventListener("keydown", (event) => {
        if (event.key === "Enter" && !join.disabled) join.click();
      });
      sync();
      box.append(h("div", { class: "quick-field" }, password, reveal));
      // Focus after the row has opened.
      requestAnimationFrame(() => password?.focus({ preventScroll: true }));
    }
    join.addEventListener("click", () => void startJoin(network, password?.value ?? null));
    box.append(join);
    return box;
  }

  async function startJoin(network: WifiNetwork, password: string | null): Promise<void> {
    message = null;
    joining = { ssid: network.ssid, since: Date.now(), created: false };
    renderList();
    try {
      const result = await arc.quickWifiJoin(network.ssid, password);
      switch (result) {
        case "started":
        case "startedNew":
          joining.created = result === "startedNew";
          return;
        case "needsPassword":
          fail(network.ssid, "Нужен пароль сети.");
          return;
        case "badPassword":
          fail(network.ssid, "Пароль должен быть от 8 до 63 символов.");
          return;
        case "unsupported":
          fail(network.ssid, "Эта сеть подключается только через параметры Windows.");
          return;
        case "notInRange":
          fail(network.ssid, "Сеть больше не в зоне доступа.");
          return;
      }
    } catch {
      fail(network.ssid, "Не удалось подключиться.");
    }
  }

  function fail(ssid: string, text: string): void {
    joining = null;
    message = { ssid, text };
    expanded = ssid;
    renderList();
  }

  function watchJoin(next: NetworkState): void {
    if (!joining) return;
    const target = next.networks.find((n) => n.ssid === joining?.ssid);
    if (target?.connected) {
      joining = null;
      expanded = null;
      return;
    }
    if (Date.now() - joining.since > JOIN_TIMEOUT_MS) {
      const { ssid, created } = joining;
      // A wrong password leaves a profile behind: remove the one ARC made.
      if (created) void arc.quickWifiForget(ssid).catch(() => undefined);
      fail(ssid, created ? "Не удалось подключиться. Проверьте пароль." : "Не удалось подключиться.");
    }
  }

  function row(network: WifiNetwork): HTMLElement {
    const head = h(
      "button",
      { class: "quick-net-head", type: "button", "aria-expanded": "false" },
      h("span", { class: "quick-net-signal" }, quickGlyph.wifi(signalBars(network.signal))),
      h("span", { class: "quick-net-text" }, h("span", { class: "quick-net-name" }), h("span", { class: "quick-net-detail" })),
      h("span", { class: "quick-net-lock" }, quickGlyph.lock()),
    );
    const drawer = h("div", { class: "quick-drawer" }, h("div", { class: "quick-drawer-inner" }));
    const el = h("div", { class: "quick-net", role: "listitem" }, head, drawer);
    head.addEventListener("click", () => {
      expanded = expanded === network.ssid ? null : network.ssid;
      if (message?.ssid !== expanded) message = null;
      renderList();
    });
    return el;
  }

  function updateRow(el: HTMLElement, network: WifiNetwork): void {
    const isOpen = expanded === network.ssid;
    const busy = joining?.ssid === network.ssid;
    el.classList.toggle("is-connected", network.connected);
    el.classList.toggle("is-busy", busy);
    el.querySelector(".quick-net-name")!.textContent = network.ssid;
    el.querySelector(".quick-net-detail")!.textContent = networkDetail(network, busy);
    el.querySelector<HTMLElement>(".quick-net-lock")!.hidden = !network.secured;
    el.querySelector(".quick-net-signal")!.replaceChildren(quickGlyph.wifi(signalBars(network.signal)));
    const head = el.querySelector<HTMLElement>(".quick-net-head")!;
    const wasOpen = head.getAttribute("aria-expanded") === "true";
    head.setAttribute("aria-expanded", String(isOpen));
    el.classList.toggle("is-open", isOpen);
    const inner = el.querySelector<HTMLElement>(".quick-drawer-inner")!;
    // Rebuild the actions only when they change, so typing is never lost.
    const key = `${isOpen}|${network.connected}|${busy}|${message?.ssid === network.ssid ? message.text : ""}`;
    if (inner.dataset["key"] !== key || (isOpen && !wasOpen)) {
      inner.dataset["key"] = key;
      inner.replaceChildren(isOpen ? actions(network) : "");
    }
  }

  function renderList(): void {
    if (!state) return;
    const networks = state.networks;
    const n = noteFor(state);
    note.replaceChildren(...(n ? [n] : []));
    note.hidden = !n;
    listTitle.hidden = list.hidden = networks.length === 0;
    const seen = new Set<string>();
    networks.forEach((network, index) => {
      seen.add(network.ssid);
      let el = rows.get(network.ssid);
      if (!el) {
        el = row(network);
        rows.set(network.ssid, el);
        el.classList.add("is-entering");
      }
      updateRow(el, network);
      if (list.children[index] !== el) list.insertBefore(el, list.children[index] ?? null);
    });
    for (const [ssid, el] of rows) {
      if (seen.has(ssid)) continue;
      rows.delete(ssid);
      el.remove();
    }
  }

  function render(next: NetworkState): void {
    state = next;
    wifi.set(next.wifiPresent ? next.wifiOn : undefined);
    bluetooth.set(next.bluetoothOn);
    airplane.set(next.airplane);
    const connected = next.networks.find((n) => n.connected);
    wifi.detail.textContent = next.wifiOn ? (connected?.ssid ?? "Вкл.") : "Выкл.";
    tiles.hidden = wifi.el.hidden && bluetooth.el.hidden && airplane.el.hidden;
    status.replaceChildren(
      h("span", { class: "quick-status-icon" }, next.connection.kind === "wifi" ? quickGlyph.wifi(4) : quickGlyph.ethernet()),
      h("span", {}, connectionLine(next)),
    );
    status.classList.toggle("is-offline", next.connection.connectivity !== "internet");
    watchJoin(next);
    renderList();
  }

  async function refresh(scan: boolean): Promise<void> {
    try {
      render(await arc.quickNetwork(scan));
    } catch (error) {
      void arc.log("warn", `quick network: ${String(error)}`);
    }
  }

  return {
    title: "Сеть",
    el,
    ready: refresh(false),
    open() {
      reads = 0;
      void refresh(true);
      setTimeout(() => void refresh(false), AFTER_SCAN_MS);
      clearInterval(timer);
      timer = setInterval(() => {
        reads += 1;
        void refresh(joining !== null ? false : reads % SCAN_EVERY === 0);
      }, REFRESH_MS);
    },
    close() {
      clearInterval(timer);
      timer = undefined;
      expanded = null;
      message = null;
      if (state) renderList();
    },
  };
}
