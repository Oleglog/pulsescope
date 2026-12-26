(() => {
  if (window.__pulsescopeMusicBridgeInstalled) {
    return;
  }
  window.__pulsescopeMusicBridgeInstalled = true;

  const HOST = location.hostname.toLowerCase();
  const IS_YM = HOST.includes("music.yandex.");
  const IS_VK = HOST.includes("vk.com") || HOST.includes("vk.ru");
  const IS_DEEZER = HOST.includes("deezer.com");

  function clamp01(v) {
    const n = Number(v);
    return Number.isFinite(n) ? Math.max(0, Math.min(1, n)) : 0;
  }

  function getAdapter() {
    if (IS_YM) {
      const api = window.externalAPI;
      if (api && typeof api.getVolume === "function" && typeof api.setVolume === "function") {
        return {
          read() {
            const raw = Number(api.getVolume());
            const volume = clamp01(raw > 1.01 ? raw / 100 : raw);
            const muted =
              typeof api.isMuted === "function" ? Boolean(api.isMuted()) : volume <= 0.001;
            return { volume, muted };
          },
          setVolume(v) {
            api.setVolume(clamp01(v));
          },
          setMuted(m) {
            if (typeof api.toggleMute === "function" && typeof api.isMuted === "function") {
              if (Boolean(api.isMuted()) !== m) {
                api.toggleMute();
              }
            } else if (m) {
              api.setVolume(0);
            }
          },
        };
      }
      return null;
    }

    if (IS_VK && typeof window.getAudioPlayer === "function") {
      const ap = window.getAudioPlayer();
      if (ap && typeof ap.getVolume === "function" && typeof ap.setVolume === "function") {
        return {
          read() {
            const volume = clamp01(ap.getVolume());
            const muted =
              typeof ap.isMuted === "function" ? Boolean(ap.isMuted()) : volume <= 0.001;
            return { volume, muted };
          },
          setVolume(v) {
            ap.setVolume(clamp01(v));
          },
          setMuted(m) {
            if (typeof ap.toggleMute === "function" && typeof ap.isMuted === "function") {
              if (Boolean(ap.isMuted()) !== m) {
                ap.toggleMute();
              }
            } else if (m && typeof ap.setVolume === "function") {
              ap.setVolume(0);
            }
          },
        };
      }
      return null;
    }

    if (IS_DEEZER && window.dzPlayer && typeof window.dzPlayer.getVolume === "function") {
      const dz = window.dzPlayer;
      const canSet =
        typeof dz.setVolume === "function" ||
        (dz.control && typeof dz.control.setVolume === "function");
      if (!canSet) return null;
      return {
        read() {
          const volume = clamp01(dz.getVolume());
          const muted =
            typeof dz.isMuted === "function" ? Boolean(dz.isMuted()) : volume <= 0.001;
          return { volume, muted };
        },
        setVolume(v) {
          const c = clamp01(v);
          if (typeof dz.setVolume === "function") {
            dz.setVolume(c);
          } else if (dz.control && typeof dz.control.setVolume === "function") {
            dz.control.setVolume(c);
          }
        },
        setMuted(m) {
          if (dz.control && typeof dz.control.mute === "function") {
            dz.control.mute(Boolean(m));
          } else if (typeof dz.setMuted === "function") {
            dz.setMuted(Boolean(m));
          }
        },
      };
    }

    return null;
  }

  function postState(adapter) {
    if (!adapter) {
      window.postMessage(
        { source: "pulsescope-ext-api", hasApi: false },
        window.location.origin
      );
      return;
    }
    try {
      const st = adapter.read();
      window.postMessage(
        { source: "pulsescope-ext-api", hasApi: true, volume: st.volume, muted: st.muted },
        window.location.origin
      );
    } catch {
      window.postMessage(
        { source: "pulsescope-ext-api", hasApi: false },
        window.location.origin
      );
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
    const adapter = getAdapter();
    if (!adapter) {
      postState(null);
      return;
    }
    try {
      if (typeof data.setVolume === "number") {
        adapter.setVolume(data.setVolume);
      }
      if (typeof data.setMuted === "boolean") {
        adapter.setMuted(data.setMuted);
      }
    } catch {
      // Ignore transient player errors and still report state
    }
    postState(adapter);
  });
})();
