// The button: starts or stops sending this tab's sound.
const $ = (id) => document.getElementById(id);
const t = (key, ...args) => chrome.i18n.getMessage(key, args);

let state = { phase: "idle" };

function draw() {
  const active = state.phase !== "idle";
  $("codeLabel").textContent = t("code");
  $("codeRow").hidden = active;
  $("go").textContent = t(active ? "stop" : "start");
  $("status").textContent =
    state.phase === "active" ? t("active", state.title) : state.phase === "connecting" ? t("connecting") : state.error ? t(`error_${state.error}`) : "";
}

$("go").onclick = async () => {
  if (state.phase !== "idle") return chrome.runtime.sendMessage({ to: "background", type: "stop" });
  const code = $("code").value.replace(/\D/g, "");
  await chrome.storage.local.set({ code });
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  chrome.runtime.sendMessage({ to: "background", type: "start", tabId: tab.id, title: tab.title || "", code });
};

chrome.storage.session.onChanged.addListener((c) => { if (c.state) { state = c.state.newValue; draw(); } });
(async () => {
  $("code").value = (await chrome.storage.local.get("code")).code || "";
  state = (await chrome.storage.session.get("state")).state || state;
  draw();
})();
