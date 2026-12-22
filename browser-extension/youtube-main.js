(() => {
  if (window.__pulsescopeYtBridgeInstalled) {
    return;
  }
  window.__pulsescopeYtBridgeInstalled = true;

  function getPlayer() {
    return document.getElementById("movie_player") || document.querySelector(".html5-video-player");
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
      if (typeof data.setVolume === "number" && typeof player.setVolume === "function") {
        const pct = Math.max(0, Math.min(100, Math.round(data.setVolume * 100)));
        player.setVolume(pct);
      }
      if (typeof data.setMuted === "boolean") {
        if (data.setMuted && typeof player.mute === "function") {
          player.mute();
        } else if (!data.setMuted && typeof player.unMute === "function") {
          player.unMute();
        }
      }
      if (data.query === true) {
        postState();
        return;
      }
      postState();
    } catch {
      // Ignore transient YouTube player lifecycle errors
    }
  });
})();
