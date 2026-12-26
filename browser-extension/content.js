(() => {
  const HOST = location.hostname.toLowerCase();
  const IS_YT = HOST.includes("youtube.com");
  const IS_TWITCH = HOST.includes("twitch.tv");
  const IS_YM = HOST.includes("music.yandex.");
  const IS_MUSIC_SITE =
    IS_YM ||
    HOST === "music.youtube.com" ||
    HOST.includes("open.spotify.com") ||
    HOST.includes("soundcloud.com") ||
    HOST.includes("bandcamp.com") ||
    HOST.includes("deezer.com") ||
    HOST.includes("tidal.com") ||
    HOST === "music.apple.com";

  let lastAckSeq = 0;
  let ytState = null;
  let pollTimer = null;
  let stopped = false;

  if (IS_YT) {
    window.addEventListener("message", (event) => {
      if (event.source !== window || event.origin !== window.location.origin) {
        return;
      }
      const data = event.data;
      if (!data || data.source !== "pulsescope-ext-yt") {
        return;
      }
      if (typeof data.volume === "number") {
        ytState = {
          volume: Math.max(0, Math.min(1, data.volume)),
          muted: Boolean(data.muted),
        };
      }
    });
  }

  function siteLabel() {
    if (HOST === "music.youtube.com") return "YouTube Music";
    if (IS_YT) return "YouTube";
    if (IS_TWITCH) return "Twitch";
    if (IS_YM) return "Яндекс Музыка";
    if (HOST.includes("open.spotify.com")) return "Spotify Web";
    if (HOST.includes("soundcloud.com")) return "SoundCloud";
    if (HOST.includes("vk.com") || HOST.includes("vkvideo.ru")) return "VK";
    if (HOST.includes("kick.com")) return "Kick";
    if (HOST.includes("rutube.ru")) return "Rutube";
    if (HOST.includes("kinopoisk.ru")) return "Кинопоиск";
    if (HOST.includes("netflix.com")) return "Netflix";
    if (HOST.includes("bandcamp.com")) return "Bandcamp";
    if (HOST.includes("deezer.com")) return "Deezer";
    if (HOST.includes("tidal.com")) return "Tidal";
    if (HOST === "music.apple.com") return "Apple Music";
    return HOST.replace(/^www\./, "");
  }

  function findActiveMedia() {
    const items = Array.from(document.querySelectorAll("video, audio"));
    if (!items.length) return null;

    const playing = items.filter((el) => !el.paused && !el.ended && el.readyState > 0);
    const pool = playing.length ? playing : items;

    let best = pool[0];
    let bestScore = -1;
    for (const el of pool) {
      const rect = el.getBoundingClientRect();
      const area = rect.width * rect.height;
      let score = el.tagName === "VIDEO" ? area : 500;
      if (!el.paused && !el.ended) score += 10_000_000;
      if (el.currentSrc) score += 1_000;
      if (score > bestScore) {
        bestScore = score;
        best = el;
      }
    }
    return best;
  }

  function findRepeatButton() {
    if (IS_TWITCH) return null;
    const selectors = [
      'button[data-test-id*="REPEAT" i]',
      'button[data-testid*="repeat" i]',
      'button[aria-label*="повтор" i]',
      'button[aria-label*="repeat" i]',
      'button.repeatControl',
    ];
    for (const sel of selectors) {
      const btn = document.querySelector(sel);
      if (btn && btn instanceof HTMLElement) {
        return btn;
      }
    }
    return null;
  }

  function readRepeatMode(media) {
    if (IS_TWITCH) {
      return { canRepeat: false, mode: "off" };
    }
    const btn = findRepeatButton();
    if (btn) {
      const label = (
        (btn.getAttribute("aria-label") || "") +
        " " +
        (btn.getAttribute("title") || "") +
        " " +
        (btn.getAttribute("data-test-id") || "")
      ).toLowerCase();
      const pressed = btn.getAttribute("aria-pressed");
      const checked = btn.getAttribute("aria-checked");
      const active =
        pressed === "true" ||
        checked === "true" ||
        btn.classList.contains("m-repeat_one") ||
        btn.classList.contains("m-repeat_all") ||
        btn.classList.contains("is-active");
      if (label.includes("one") || label.includes("один") || (label.includes("трек") && active)) {
        return { canRepeat: true, mode: "one" };
      }
      if (active || label.includes("disable repeat") || label.includes("выключить повтор")) {
        return { canRepeat: true, mode: "all" };
      }
      return { canRepeat: true, mode: "off" };
    }
    if (IS_MUSIC_SITE && media) {
      return { canRepeat: true, mode: media.loop ? "one" : "off" };
    }
    return { canRepeat: false, mode: "off" };
  }

  function setReactRangeValue(input, rawValue) {
    const min = Number(input.min || 0);
    const max = Number(input.max || 1);
    const clamped = Math.max(min, Math.min(max, rawValue));
    const proto = window.HTMLInputElement.prototype;
    const setter = Object.getOwnPropertyDescriptor(proto, "value")?.set;
    if (setter) {
      setter.call(input, String(clamped));
    } else {
      input.value = String(clamped);
    }
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.dispatchEvent(new Event("change", { bubbles: true }));
  }

  function clickRoleSlider(slider, frac) {
    const rect = slider.getBoundingClientRect();
    if (!rect || (rect.width < 12 && rect.height < 12)) return false;
    const f = Math.max(0, Math.min(1, frac));
    const vertical = rect.height > rect.width * 2;
    const cx = vertical ? rect.left + rect.width / 2 : rect.left + 1 + (rect.width - 2) * f;
    const cy = vertical ? rect.bottom - 1 - (rect.height - 2) * f : rect.top + rect.height / 2;
    const opts = { bubbles: true, cancelable: true, view: window, clientX: cx, clientY: cy, button: 0, buttons: 1 };
    slider.dispatchEvent(new PointerEvent("pointerdown", { ...opts, pointerId: 1, pointerType: "mouse" }));
    slider.dispatchEvent(new MouseEvent("mousedown", opts));
    slider.dispatchEvent(new PointerEvent("pointerup", { ...opts, buttons: 0, pointerId: 1, pointerType: "mouse" }));
    slider.dispatchEvent(new MouseEvent("mouseup", { ...opts, buttons: 0 }));
    slider.dispatchEvent(new MouseEvent("click", { ...opts, buttons: 0 }));
    return true;
  }

  function findCustomVolumeSlider() {
    return document.querySelector(
      '[role="slider"][aria-label*="громк" i], [role="slider"][aria-label*="volume" i], [data-testid="volume-bar"] [role="slider"]'
    );
  }

  function findMuteButton() {
    return document.querySelector(
      'button[data-a-target="player-mute-unmute-button"], button[data-testid="volume-bar-toggle-mute-button"], button[aria-label*="выключить звук" i], button[aria-label*="включить звук" i], button[aria-label*="без звука" i], button[aria-label*="mute" i], button[aria-label*="unmute" i]'
    );
  }

  function readRoleSliderFrac(slider) {
    if (!slider) return null;
    const now = Number(slider.getAttribute("aria-valuenow"));
    const min = Number(slider.getAttribute("aria-valuemin") || 0);
    const max = Number(slider.getAttribute("aria-valuemax") || 100);
    if (!Number.isFinite(now) || !Number.isFinite(min) || !Number.isFinite(max) || max <= min) {
      return null;
    }
    return Math.max(0, Math.min(1, (now - min) / (max - min)));
  }

  function applyCommand(cmd, media) {
    if (!cmd || typeof cmd.seq !== "number" || cmd.seq <= lastAckSeq) {
      return;
    }
    lastAckSeq = cmd.seq;

    if (IS_YT) {
      window.postMessage(
        {
          source: "pulsescope-ext-cmd",
          setVolume: typeof cmd.set_volume === "number" ? cmd.set_volume : undefined,
          setMuted: typeof cmd.set_muted === "boolean" ? cmd.set_muted : undefined,
        },
        window.location.origin
      );
      if (typeof cmd.set_volume === "number") {
        const v = Math.max(0, Math.min(1, cmd.set_volume));
        ytState = { volume: v, muted: typeof cmd.set_muted === "boolean" ? cmd.set_muted : ytState?.muted || false };
      } else if (typeof cmd.set_muted === "boolean" && ytState) {
        ytState = { ...ytState, muted: cmd.set_muted };
      }
    } else if (IS_TWITCH) {
      const slider =
        document.querySelector('input[data-a-target="player-volume-slider"]') ||
        document.querySelector('input[id*="player-volume-slider"]');
      if (typeof cmd.set_volume === "number") {
        const v = Math.max(0, Math.min(1, cmd.set_volume));
        if (slider instanceof HTMLInputElement) {
          setReactRangeValue(slider, v);
        }
        if (media) {
          media.volume = v;
        }
      }
      if (typeof cmd.set_muted === "boolean") {
        const muteBtn = document.querySelector('button[data-a-target="player-mute-unmute-button"]');
        if (media && media.muted !== cmd.set_muted && muteBtn instanceof HTMLElement) {
          muteBtn.click();
        } else if (media) {
          media.muted = cmd.set_muted;
        }
      }
    } else {
      if (typeof cmd.set_volume === "number") {
        const v = Math.max(0, Math.min(1, cmd.set_volume));
        const slider = document.querySelector(
          'input[type="range"][aria-label*="громк" i], input[type="range"][aria-label*="volume" i]'
        );
        if (slider instanceof HTMLInputElement) {
          const max = Number(slider.max || 1);
          setReactRangeValue(slider, max > 2 ? Math.round(v * max) : v);
        } else {
          const roleSlider = findCustomVolumeSlider();
          if (roleSlider instanceof HTMLElement) {
            clickRoleSlider(roleSlider, v);
          }
        }
        if (media) {
          media.volume = v;
        }
      }
      if (typeof cmd.set_muted === "boolean" && media) {
        const muteBtn = findMuteButton();
        if (media.muted !== cmd.set_muted && muteBtn instanceof HTMLElement) {
          muteBtn.click();
        } else {
          media.muted = cmd.set_muted;
        }
      }
    }

    if (cmd.toggle_repeat) {
      const btn = findRepeatButton();
      if (btn) {
        btn.click();
      } else if (media) {
        media.loop = !media.loop;
      }
    }
  }

  function scheduleNext(delayMs) {
    if (stopped) return;
    if (pollTimer !== null) {
      clearTimeout(pollTimer);
    }
    pollTimer = setTimeout(() => {
      void syncTick();
    }, delayMs);
  }

  async function syncTick() {
    if (!chrome.runtime?.id) {
      stopped = true;
      return;
    }
    if (IS_YT) {
      window.postMessage({ source: "pulsescope-ext-cmd", query: true }, window.location.origin);
    }
    const media = findActiveMedia();
    if (!media && !ytState) {
      scheduleNext(1200);
      return;
    }
    const isPlaying = Boolean(media && !media.paused && !media.ended && media.readyState > 0);
    const customFrac = !IS_YT && !IS_TWITCH ? readRoleSliderFrac(findCustomVolumeSlider()) : null;
    const vol = IS_YT && ytState
      ? ytState.volume
      : customFrac !== null
        ? customFrac
        : media
          ? media.volume
          : 1;
    const muted = IS_YT && ytState ? ytState.muted : media ? media.muted : false;
    const rep = readRepeatMode(media);

    try {
      const res = await chrome.runtime.sendMessage({
        type: "sync",
        payload: {
          site: siteLabel(),
          host: location.hostname,
          title: (document.title || "").slice(0, 200),
          volume: Math.max(0, Math.min(1, Number(vol) || 0)),
          muted: Boolean(muted),
          is_playing: isPlaying,
          can_repeat: rep.canRepeat,
          repeat_mode: rep.mode,
          ack_seq: lastAckSeq,
        },
      });
      if (!res || !res.ok) {
        scheduleNext(1800);
        return;
      }
      if (res.command) {
        applyCommand(res.command, media);
      }
      scheduleNext(isPlaying ? 220 : 900);
    } catch {
      scheduleNext(1800);
    }
  }

  void syncTick();
})();
