(() => {
  if (window.__pulsescopeYtBridgeInstalled) {
    return;
  }
  window.__pulsescopeYtBridgeInstalled = true;

  const IS_YTM = location.hostname.toLowerCase() === "music.youtube.com";

  function getPlayer() {
    if (IS_YTM) {
      const bar = document.querySelector("ytmusic-player-bar");
      if (bar && bar.playerApi_ && typeof bar.playerApi_.getVolume === "function") {
        return bar.playerApi_;
      }
    }
    return document.getElementById("movie_player") || document.querySelector(".html5-video-player");
  }

  function syncYtmSliderUi(pct, muted) {
    if (!IS_YTM) return;
    const visual = muted ? 0 : pct;
    const ids = ["volume-slider", "expand-volume-slider"];
    for (const id of ids) {
      const el = document.getElementById(id);
      if (!el) continue;
      try {
        el.value = visual;
        el.setAttribute("value", String(visual));
        el.setAttribute("aria-valuenow", String(visual));
        el.dispatchEvent(new Event("input", { bubbles: true }));
        el.dispatchEvent(new Event("change", { bubbles: true }));
        el.dispatchEvent(new CustomEvent("immediate-value-changed", { detail: { value: visual }, bubbles: true }));
      } catch {
        // Ignore Polymer slider lifecycle errors
      }
    }
  }

  function readState() {
    const player = getPlayer();
    if (!player || typeof player.getVolume !== "function") {
      return null;
    }
    const vol = Math.max(0, Math.min(100, Number(player.getVolume()) || 0));
    const muted = typeof player.isMuted === "function" ? Boolean(player.isMuted()) : false;
    return { volume: vol / 100, muted };
  }

  function postState() {
    const state = readState();
    if (state) {
      window.postMessage({ source: "pulsescope-ext-yt", ...state }, window.location.origin);
    }
  }

  window.addEventListener("message", (event) => {
    if (event.source !== window || event.origin !== window.location.origin) {
      return;
    }
    const data = event.data;
    if (!data || data.source !== "pulsescope-ext-cmd") {
      return;
    }
    const player = getPlayer();
    if (!player) {
      return;
    }
    try {
      let targetPct = null;
      let targetMuted = null;
      if (typeof data.setVolume === "number" && typeof player.setVolume === "function") {
        targetPct = Math.max(0, Math.min(100, Math.round(data.setVolume * 100)));
        player.setVolume(targetPct);
      }
      if (typeof data.setMuted === "boolean") {
        targetMuted = data.setMuted;
        if (data.setMuted && typeof player.mute === "function") {
          player.mute();
        } else if (!data.setMuted && typeof player.unMute === "function") {
          player.unMute();
        }
      }
      if (targetPct !== null || targetMuted !== null) {
        const cur = readState();
        const effPct = targetPct !== null ? targetPct : cur ? Math.round(cur.volume * 100) : 100;
        const effMuted = targetMuted !== null ? targetMuted : cur ? cur.muted : false;
        syncYtmSliderUi(effPct, effMuted);
      }
      postState();
    } catch {
      // Ignore transient YouTube player lifecycle errors
    }
  });
})();
