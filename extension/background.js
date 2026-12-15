// Opens the hidden page that captures the tab (a service worker can't), and keeps track of how it goes.
const PAGE = "offscreen.html";
const exists = async () => (await chrome.runtime.getContexts({ contextTypes: ["OFFSCREEN_DOCUMENT"] })).length > 0;

async function setState(state) {
  await chrome.storage.session.set({ state });
  await chrome.action.setBadgeText({ text: state.phase === "active" ? "●" : "" });
  await chrome.action.setBadgeBackgroundColor({ color: "#c62828" });
}

async function close() {
  if (await exists()) await chrome.offscreen.closeDocument();
}

async function start({ tabId, title, code }) {
  await close();
  await setState({ phase: "connecting", title });
  let streamId;
  try {
    streamId = await chrome.tabCapture.getMediaStreamId({ targetTabId: tabId });
  } catch (e) {
    console.warn(e);
    return setState({ phase: "idle", error: "capture" });
  }
  await chrome.offscreen.createDocument({ url: PAGE, reasons: ["USER_MEDIA"], justification: "Captures the tab's sound" });
  chrome.runtime.sendMessage({ to: "offscreen", type: "start", streamId, title, code });
}

chrome.runtime.onMessage.addListener((m) => {
  if (m.to !== "background") return;
  if (m.type === "start") start(m);
  if (m.type === "active") setState({ phase: "active", title: m.title });
  if (m.type === "stop" || m.type === "ended") close().then(() => setState({ phase: "idle", error: m.error }));
});
