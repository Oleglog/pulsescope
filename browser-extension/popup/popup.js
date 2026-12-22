const dot = document.getElementById("status-dot");
const statusText = document.getElementById("status-text");
const metaBox = document.getElementById("meta-box");
const metaSite = document.getElementById("meta-site");
const metaVol = document.getElementById("meta-vol");
const refreshBtn = document.getElementById("refresh-btn");

async function loadStatus() {
  statusText.textContent = "Проверка подключения...";
  try {
    const res = await chrome.runtime.sendMessage({ type: "status" });
    if (!res || !res.ok) {
      dot.classList.remove("ok");
      statusText.textContent = "PulseScope не запущен (порт 47321)";
      metaBox.hidden = true;
      return;
    }
    dot.classList.add("ok");
    if (res.active) {
      statusText.textContent = "Подключено к PulseScope";
      metaSite.textContent = res.active.site || "Вкладка";
      const pct = Math.round((Number(res.active.volume) || 0) * 100);
      metaVol.textContent = res.active.muted ? "Без звука" : `${pct}%`;
      metaBox.hidden = false;
    } else {
      statusText.textContent = "PulseScope запущен, активной вкладки нет";
      metaBox.hidden = true;
    }
  } catch {
    dot.classList.remove("ok");
    statusText.textContent = "Нет связи с расширением";
    metaBox.hidden = true;
  }
}

refreshBtn.addEventListener("click", () => {
  void loadStatus();
});

void loadStatus();
