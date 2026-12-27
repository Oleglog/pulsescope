const dot = document.getElementById("status-dot");
const statusText = document.getElementById("status-text");
const metaBox = document.getElementById("meta-box");
const metaSite = document.getElementById("meta-site");
const metaMode = document.getElementById("meta-mode");
const metaVol = document.getElementById("meta-vol");
const refreshBtn = document.getElementById("refresh-btn");

function modeLabel(mode) {
  if (mode === "player_api") return "API плеера";
  if (mode === "player_ui") return "Ползунок плеера";
  if (mode === "media") return "Медиаэлемент";
  if (mode === "none") return "Поиск слайдера";
  return "Подключено";
}

function setDotState(state) {
  dot.classList.remove("ok", "idle", "err");
  if (state) {
    dot.classList.add(state);
  }
}

async function loadStatus() {
  refreshBtn.disabled = true;
  statusText.textContent = "Проверка подключения...";
  try {
    const res = await chrome.runtime.sendMessage({ type: "status" });
    if (!res || !res.ok) {
      setDotState("err");
      statusText.textContent = "PulseScope не запущен (порт 47321)";
      metaBox.hidden = true;
      return;
    }
    if (res.active) {
      setDotState("ok");
      statusText.textContent = "Подключено к PulseScope";
      metaSite.textContent = res.active.site || "Вкладка";
      metaMode.textContent = modeLabel(res.active.volume_mode);
      const pct = Math.round((Number(res.active.volume) || 0) * 100);
      metaVol.textContent = res.active.muted ? "Без звука" : `${pct}%`;
      metaBox.hidden = false;
    } else {
      setDotState("idle");
      statusText.textContent = "PulseScope запущен, активной вкладки нет";
      metaBox.hidden = true;
    }
  } catch {
    setDotState("err");
    statusText.textContent = "Нет связи с расширением";
    metaBox.hidden = true;
  } finally {
    refreshBtn.disabled = false;
  }
}

refreshBtn.addEventListener("click", () => {
  void loadStatus();
});

void loadStatus();
