const BRIDGE_URL = "http://127.0.0.1:47321";

async function postSync(tabId, payload) {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 700);
  try {
    const res = await fetch(`${BRIDGE_URL}/bridge/sync`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ ...payload, tab_id: String(tabId) }),
      signal: controller.signal,
    });
    if (!res.ok) {
      return { ok: false, command: null };
    }
    return await res.json();
  } catch {
    return { ok: false, command: null };
  } finally {
    clearTimeout(timer);
  }
}

async function getStatus() {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 700);
  try {
    const res = await fetch(`${BRIDGE_URL}/bridge/status`, {
      method: "GET",
      signal: controller.signal,
    });
    if (!res.ok) {
      return { ok: false, active: null };
    }
    return await res.json();
  } catch {
    return { ok: false, active: null };
  } finally {
    clearTimeout(timer);
  }
}

chrome.runtime.onMessage.addListener((message, sender, sendResponse) => {
  if (!message || typeof message !== "object") {
    return false;
  }
  if (message.type === "sync") {
    const tabId = sender.tab && typeof sender.tab.id === "number" ? sender.tab.id : 0;
    (async () => {
      const data = await postSync(tabId, message.payload || {});
      sendResponse(data);
    })();
    return true;
  }
  if (message.type === "status") {
    (async () => {
      const data = await getStatus();
      sendResponse(data);
    })();
    return true;
  }
  return false;
});
