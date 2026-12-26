(() => {
  const HOST = location.hostname.toLowerCase();
  const IS_YT = HOST.includes("youtube.com");
  const IS_YTM = HOST === "music.youtube.com";
  const IS_TWITCH = HOST.includes("twitch.tv");
  const IS_YM = HOST.includes("music.yandex.");
  const IS_SPOTIFY = HOST.includes("open.spotify.com");
  const IS_SC = HOST.includes("soundcloud.com");
  const IS_VK = HOST.includes("vk.com") || HOST.includes("vk.ru");
  const IS_ZVUK = HOST.includes("zvuk.com");
  const IS_DEEZER = HOST.includes("deezer.com");
  const IS_APPLE = HOST === "music.apple.com";
  const IS_TIDAL = HOST.includes("tidal.com");
  const IS_BANDCAMP = HOST.includes("bandcamp.com");
  const HAS_MAIN_MUSIC_API = IS_YM || IS_VK || IS_DEEZER;

  const IS_MUSIC_SITE =
    IS_YM ||
    IS_YTM ||
    IS_SPOTIFY ||
    IS_SC ||
    IS_ZVUK ||
    IS_BANDCAMP ||
    IS_DEEZER ||
    IS_TIDAL ||
    IS_APPLE;

  let lastAckSeq = 0;
  let ytState = null;
  let apiState = null; // { hasApi: boolean, volume?: number, muted?: boolean }
  let lastKnownVolume = null;
  let lastKnownMuted = false;
  let lastVolumeMode = "none";
  let cmdInFlight = false;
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
          volume: clamp01(data.volume),
          muted: Boolean(data.muted),
        };
      }
    });
  }

  if (HAS_MAIN_MUSIC_API) {
    window.addEventListener("message", (event) => {
      if (event.source !== window || event.origin !== window.location.origin) {
        return;
      }
      const data = event.data;
      if (!data || data.source !== "pulsescope-ext-api") {
        return;
      }
      if (data.hasApi && typeof data.volume === "number") {
        apiState = {
          hasApi: true,
          volume: clamp01(data.volume),
          muted: Boolean(data.muted),
        };
      } else {
        apiState = { hasApi: false };
      }
    });
  }

  function clamp01(v) {
    const n = Number(v);
    return Number.isFinite(n) ? Math.max(0, Math.min(1, n)) : 0;
  }

  function sleep(ms) {
    return new Promise((resolve) => setTimeout(resolve, ms));
  }

  function siteLabel() {
    if (IS_YTM) return "YouTube Music";
    if (IS_YT) return "YouTube";
    if (IS_TWITCH) return "Twitch";
    if (IS_YM) return "Яндекс Музыка";
    if (IS_SPOTIFY) return "Spotify Web";
    if (IS_SC) return "SoundCloud";
    if (IS_ZVUK) return "Звук";
    if (IS_VK || HOST.includes("vkvideo.ru")) return "VK";
    if (HOST.includes("kick.com")) return "Kick";
    if (HOST.includes("rutube.ru")) return "Rutube";
    if (HOST.includes("kinopoisk.ru")) return "Кинопоиск";
    if (HOST.includes("netflix.com")) return "Netflix";
    if (IS_BANDCAMP) return "Bandcamp";
    if (IS_DEEZER) return "Deezer";
    if (IS_TIDAL) return "Tidal";
    if (IS_APPLE) return "Apple Music";
    return HOST.replace(/^www\./, "");
  }

  function queryAllDeep(selector, root = document, maxDepth = 4) {
    const out = [];
    const seen = new Set();
    const walk = (node, depth) => {
      if (!node || depth > maxDepth || seen.has(node)) return;
      seen.add(node);
      if (typeof node.querySelectorAll === "function") {
        for (const el of node.querySelectorAll(selector)) {
          out.push(el);
        }
        if (depth < maxDepth) {
          for (const el of node.querySelectorAll("*")) {
            if (el.shadowRoot) {
              walk(el.shadowRoot, depth + 1);
            }
          }
        }
      }
    };
    walk(root, 0);
    return out;
  }

  function elementMetaRaw(el) {
    if (!el || !(el instanceof Element)) return "";
    const cls = typeof el.className === "string" ? el.className : "";
    return [
      el.getAttribute("aria-label") || "",
      el.getAttribute("title") || "",
      el.getAttribute("name") || "",
      el.id || "",
      el.getAttribute("data-testid") || "",
      el.getAttribute("data-test-id") || "",
      el.getAttribute("data-a-target") || "",
      cls,
    ].join(" ");
  }

  function elementMeta(el) {
    return elementMetaRaw(el).toLowerCase();
  }

  function isExcludedSliderMeta(meta) {
    return (
      meta.includes("seek") ||
      meta.includes("timeline") ||
      meta.includes("перемот") ||
      meta.includes("позиц") ||
      meta.includes("время") ||
      meta.includes("duration") ||
      meta.includes("playback") ||
      meta.includes("lyric") ||
      meta.includes("микроф") ||
      /\bmic\b/.test(meta)
    );
  }

  function isVolumeMeta(meta, allowProgressInVolumeBar = false, rawMeta = "") {
    if (isExcludedSliderMeta(meta)) return false;
    if (!allowProgressInVolumeBar && meta.includes("progress")) return false;
    return (
      meta.includes("volume") ||
      meta.includes("громк") ||
      meta.includes("звук") ||
      meta.includes("change_volume") ||
      /\bvol\b/.test(meta) ||
      /vol[_-]/.test(meta) ||
      /vol[A-Z0-9]/.test(rawMeta)
    );
  }

  function isUsableElement(el) {
    if (!el || !(el instanceof HTMLElement)) return false;
    const rect = el.getBoundingClientRect();
    return rect.width >= 12 || rect.height >= 12;
  }

  function hasNonEmptyOrInput(el) {
    if (!el || !(el instanceof HTMLElement)) return false;
    if (el instanceof HTMLInputElement) return true;
    return isUsableElement(el);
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
      "button.repeatControl",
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
        (btn.getAttribute("data-test-id") || "") +
        " " +
        (btn.getAttribute("data-testid") || "")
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

  function findMuteButton() {
    const specific = [
      IS_TWITCH ? 'button[data-a-target="player-mute-unmute-button"]' : null,
      IS_SPOTIFY ? 'button[data-testid="volume-bar-toggle-mute-button"]' : null,
      IS_SC ? "button.volume__button" : null,
      IS_YM
        ? 'button[data-test-id*="VOLUME" i], button[data-test-id*="MUTE" i], [class*="ChangeVolume" i] button'
        : null,
      IS_APPLE ? 'button[data-testid*="volume" i], button[aria-label*="mute" i]' : null,
    ].filter(Boolean);

    for (const sel of specific) {
      const el = queryAllDeep(sel, document, 3)[0];
      if (el instanceof HTMLElement) return el;
    }

    const candidates = queryAllDeep("button, [role='button']", document, 3);
    for (const el of candidates) {
      const meta = elementMeta(el);
      const isMute =
        meta.includes("mute") ||
        meta.includes("unmute") ||
        meta.includes("выключить звук") ||
        meta.includes("включить звук") ||
        meta.includes("вернуть звук") ||
        meta.includes("без звука") ||
        meta.includes("отключить звук") ||
        meta.includes("звук выключ");
      const bad =
        meta.includes("mic") ||
        meta.includes("микроф") ||
        meta.includes("setting") ||
        meta.includes("настрой") ||
        meta.includes("equalizer") ||
        meta.includes("эквал") ||
        meta.includes("device") ||
        meta.includes("устройств");
      if (isMute && !bad && el instanceof HTMLElement) {
        return el;
      }
    }
    return null;
  }

  function isMuteButtonMuted(btn) {
    if (!btn) return null;
    const meta = elementMeta(btn);
    if (
      meta.includes("unmute") ||
      meta.includes("включить звук") ||
      meta.includes("вернуть звук") ||
      meta.includes("звук выключ")
    ) {
      return true;
    }
    const pressed = btn.getAttribute("aria-pressed");
    if (pressed === "true") return true;
    if (btn.classList.contains("muted") || btn.classList.contains("is-muted")) return true;
    if (
      meta.includes("mute") ||
      meta.includes("выключить звук") ||
      meta.includes("отключить звук")
    ) {
      return false;
    }
    return null;
  }

  function findVolumeHoverTrigger() {
    if (IS_SC) {
      return document.querySelector(".volume");
    }
    if (IS_YM) {
      return (
        document.querySelector('[class*="ChangeVolume" i]') ||
        document.querySelector('[data-test-id*="CHANGE_VOLUME" i]') ||
        document.querySelector('[data-test-id*="VOLUME" i]') ||
        findMuteButton()
      );
    }
    return findMuteButton();
  }

  function pickFirstSliderIn(root, allowAnyNonSeek) {
    if (!root) return null;
    const els = queryAllDeep('input[type="range"], [role="slider"]', root, 3);
    let fallback = null;
    for (const el of els) {
      const raw = elementMetaRaw(el);
      const meta = raw.toLowerCase();
      if (isExcludedSliderMeta(meta)) continue;
      if (!hasNonEmptyOrInput(el)) continue;
      if (isVolumeMeta(meta, true, raw)) {
        return el;
      }
      if (allowAnyNonSeek && !meta.includes("seek") && !fallback) {
        fallback = el;
      }
    }
    return fallback;
  }

  function findVolumeControl() {
    if (IS_TWITCH) {
      const el =
        document.querySelector('input[data-a-target="player-volume-slider"]') ||
        document.querySelector('input[id*="player-volume-slider"]');
      if (el instanceof HTMLElement) return el;
    }

    if (IS_SPOTIFY) {
      const bar = document.querySelector('[data-testid="volume-bar"]');
      if (bar) {
        const inner = pickFirstSliderIn(bar, true);
        if (inner) return inner;
        const prog = bar.querySelector('[data-testid="progress-bar"]');
        if (prog instanceof HTMLElement && isUsableElement(prog)) return prog;
        const sub = bar.querySelector('[data-testid*="volume" i][role="slider"], .progress-bar');
        if (sub instanceof HTMLElement && isUsableElement(sub)) return sub;
      }
    }

    if (IS_APPLE) {
      const el = queryAllDeep(
        'input[type="range"][data-testid="volume-control-range"], [data-testid*="volume" i] input[type="range"]',
        document,
        4
      )[0];
      if (el instanceof HTMLElement) return el;
    }

    if (IS_SC) {
      const sc = document.querySelector(".volume__sliderWrapper");
      if (sc instanceof HTMLElement) return sc;
    }

    if (IS_VK) {
      const vk =
        document.querySelector(".audio_page_player_volume_slider") ||
        document.querySelector(".top_audio_player_volume_slider");
      if (vk instanceof HTMLElement && isUsableElement(vk)) return vk;
    }

    if (IS_DEEZER) {
      const dz =
        document.querySelector('[data-testid*="volume" i] input[type="range"]') ||
        document.querySelector(".volume-slider-outer");
      if (dz instanceof HTMLElement && isUsableElement(dz)) return dz;
    }

    if (IS_YM) {
      const containers = [
        '[class*="ChangeVolume" i]',
        '[data-test-id*="VOLUME" i]',
        '[class*="VolumeControl" i]',
        '[data-test-id*="PLAYERBAR" i]',
        '[class*="PlayerBar" i]',
        "footer",
      ];
      for (const sel of containers) {
        const nodes = document.querySelectorAll(sel);
        for (const node of nodes) {
          const allowAny = /volume/i.test(sel);
          const found = pickFirstSliderIn(node, allowAny);
          if (found) return found;
        }
      }
    }

    // Universal volume-labeled slider search across the page (including Shadow DOM)
    const labeled = queryAllDeep('input[type="range"], [role="slider"]', document, 4);
    for (const el of labeled) {
      if (!hasNonEmptyOrInput(el)) continue;
      const raw = elementMetaRaw(el);
      const meta = raw.toLowerCase();
      if (isVolumeMeta(meta, false, raw)) return el;
      const parentRaw = el.parentElement ? elementMetaRaw(el.parentElement) : "";
      if (isVolumeMeta(parentRaw.toLowerCase(), true, parentRaw)) return el;
    }

    // Proximity fallback: range/slider sitting inside the same small container as the mute button
    const muteBtn = findMuteButton();
    if (muteBtn) {
      let cur = muteBtn.parentElement;
      for (let depth = 0; depth < 4 && cur; depth++) {
        const found = pickFirstSliderIn(cur, true);
        if (found) return found;
        cur = cur.parentElement;
      }
    }

    return null;
  }

  function readSliderFraction(el) {
    if (!el) return null;
    if (el instanceof HTMLInputElement) {
      const min = Number(el.min || 0);
      const max = Number(el.max || 1);
      const val = Number(el.value);
      if (Number.isFinite(val) && Number.isFinite(min) && Number.isFinite(max) && max > min) {
        return clamp01((val - min) / (max - min));
      }
    }
    const ariaNow = el.getAttribute("aria-valuenow");
    if (ariaNow !== null) {
      const now = Number(ariaNow);
      const min = Number(el.getAttribute("aria-valuemin") || 0);
      const max = Number(el.getAttribute("aria-valuemax") || 100);
      if (Number.isFinite(now) && Number.isFinite(min) && Number.isFinite(max) && max > min) {
        return clamp01((now - min) / (max - min));
      }
    }
    // Spotify progress-bar CSS variable: --progress-bar-transform: -35% (meaning 65%)
    const barHost = el.matches('[data-testid="progress-bar"]')
      ? el
      : el.closest('[data-testid="progress-bar"]') || el;
    const tfNode =
      barHost.querySelector('[style*="--progress-bar-transform"]') ||
      barHost.querySelector('[data-testid="progress-bar-fg"]') ||
      barHost;
    const inlineTransform =
      tfNode.style?.getPropertyValue("--progress-bar-transform") ||
      barHost.style?.getPropertyValue("--progress-bar-transform") ||
      getComputedStyle(tfNode).getPropertyValue("--progress-bar-transform") ||
      getComputedStyle(barHost).getPropertyValue("--progress-bar-transform");
    if (inlineTransform) {
      const m = inlineTransform.match(/(-?\d+(?:\.\d+)?)%/);
      if (m) {
        const pct = Number(m[1]);
        if (Number.isFinite(pct)) {
          return clamp01(pct <= 0 ? 1 + pct / 100 : pct / 100);
        }
      }
    }
    // Visual fill fallback for custom div sliders (SoundCloud, VK, Deezer, custom React)
    const rect = el.getBoundingClientRect();
    if (rect.width >= 16 || rect.height >= 16) {
      const fill = el.querySelector(
        '[data-testid="progress-bar-fg"], .volume__sliderProgress, .audio_page_player_volume_slider .slider_amount, .top_audio_player_volume_slider .slider_amount, .volume-slider-inner, [class*="progress" i], [class*="fill" i]'
      );
      if (fill instanceof HTMLElement) {
        const fr = fill.getBoundingClientRect();
        if (rect.height > rect.width * 2 && rect.height >= 16) {
          return clamp01(fr.height / rect.height);
        }
        if (rect.width >= 16) {
          return clamp01(fr.width / rect.width);
        }
      }
    }
    return null;
  }

  function setReactRangeValue(input, frac) {
    const min = Number(input.min || 0);
    const max = Number(input.max || 1);
    const step = Number(input.step || 0);
    let raw = min + (max - min) * clamp01(frac);
    if (Number.isFinite(step) && step > 0) {
      raw = min + Math.round((raw - min) / step) * step;
    } else if (max > 2) {
      raw = Math.round(raw);
    }
    const clamped = Math.max(min, Math.min(max, raw));
    const proto = window.HTMLInputElement.prototype;
    const setter = Object.getOwnPropertyDescriptor(proto, "value")?.set;
    if (setter) {
      setter.call(input, String(clamped));
    } else {
      input.value = String(clamped);
    }
    input.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
    input.dispatchEvent(new Event("change", { bubbles: true, composed: true }));
    return true;
  }

  function interactCustomSlider(slider, frac) {
    const rect = slider.getBoundingClientRect();
    if (!rect || (rect.width < 12 && rect.height < 12)) return false;
    const f = clamp01(frac);
    const vertical = rect.height > rect.width * 2;
    const cx = vertical ? rect.left + rect.width / 2 : rect.left + 1 + (rect.width - 2) * f;
    const cy = vertical ? rect.bottom - 1 - (rect.height - 2) * f : rect.top + rect.height / 2;
    const target =
      document.elementFromPoint(cx, cy) instanceof HTMLElement &&
      slider.contains(document.elementFromPoint(cx, cy))
        ? document.elementFromPoint(cx, cy)
        : slider;
    const base = {
      bubbles: true,
      cancelable: true,
      composed: true,
      view: window,
      clientX: cx,
      clientY: cy,
      button: 0,
      buttons: 1,
    };
    target.dispatchEvent(new PointerEvent("pointerover", { ...base, buttons: 0, pointerId: 1, pointerType: "mouse" }));
    target.dispatchEvent(new PointerEvent("pointerenter", { ...base, buttons: 0, pointerId: 1, pointerType: "mouse" }));
    target.dispatchEvent(new PointerEvent("pointerdown", { ...base, pointerId: 1, pointerType: "mouse" }));
    target.dispatchEvent(new MouseEvent("mousedown", base));
    target.dispatchEvent(new PointerEvent("pointermove", { ...base, pointerId: 1, pointerType: "mouse" }));
    target.dispatchEvent(new MouseEvent("mousemove", base));
    target.dispatchEvent(new PointerEvent("pointerup", { ...base, buttons: 0, pointerId: 1, pointerType: "mouse" }));
    target.dispatchEvent(new MouseEvent("mouseup", { ...base, buttons: 0 }));
    target.dispatchEvent(new MouseEvent("click", { ...base, buttons: 0 }));
    return true;
  }

  function dispatchHover(el, enter) {
    if (!el || !(el instanceof HTMLElement)) return;
    const rect = el.getBoundingClientRect();
    const opts = {
      bubbles: true,
      cancelable: true,
      composed: true,
      view: window,
      clientX: rect.left + rect.width / 2,
      clientY: rect.top + rect.height / 2,
    };
    if (enter) {
      el.dispatchEvent(new PointerEvent("pointerenter", { ...opts, pointerId: 1, pointerType: "mouse" }));
      el.dispatchEvent(new PointerEvent("pointerover", { ...opts, pointerId: 1, pointerType: "mouse" }));
      el.dispatchEvent(new MouseEvent("mouseenter", opts));
      el.dispatchEvent(new MouseEvent("mouseover", opts));
    } else {
      el.dispatchEvent(new PointerEvent("pointerleave", { ...opts, pointerId: 1, pointerType: "mouse" }));
      el.dispatchEvent(new MouseEvent("mouseleave", opts));
      el.dispatchEvent(new MouseEvent("mouseout", opts));
    }
  }

  async function applyUiSliderVolume(frac) {
    let ctrl = findVolumeControl();
    let hovered = null;
    if (!ctrl || (!(ctrl instanceof HTMLInputElement) && !isUsableElement(ctrl))) {
      hovered = findVolumeHoverTrigger();
      if (hovered) {
        dispatchHover(hovered, true);
        await sleep(65);
        ctrl = findVolumeControl();
      }
    }
    let ok = false;
    if (ctrl instanceof HTMLInputElement) {
      ok = setReactRangeValue(ctrl, frac);
    } else if (ctrl instanceof HTMLElement) {
      ok = interactCustomSlider(ctrl, frac);
    }
    if (hovered) {
      setTimeout(() => dispatchHover(hovered, false), 120);
    }
    return ok;
  }

  function isVkMusicOnly() {
    if (!IS_VK) return false;
    const videos = Array.from(document.querySelectorAll("video")).filter(
      (v) => !v.paused && !v.ended && v.getBoundingClientRect().width >= 160
    );
    return videos.length === 0;
  }

  async function applyCommand(cmd, media) {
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
        const v = clamp01(cmd.set_volume);
        ytState = {
          volume: v,
          muted: typeof cmd.set_muted === "boolean" ? cmd.set_muted : ytState?.muted || false,
        };
        lastKnownVolume = v;
        lastVolumeMode = "player_api";
      } else if (typeof cmd.set_muted === "boolean" && ytState) {
        ytState = { ...ytState, muted: cmd.set_muted };
        lastKnownMuted = cmd.set_muted;
        lastVolumeMode = "player_api";
      }
    } else if (HAS_MAIN_MUSIC_API && apiState && apiState.hasApi) {
      window.postMessage(
        {
          source: "pulsescope-ext-cmd",
          setVolume: typeof cmd.set_volume === "number" ? cmd.set_volume : undefined,
          setMuted: typeof cmd.set_muted === "boolean" ? cmd.set_muted : undefined,
        },
        window.location.origin
      );
      if (typeof cmd.set_volume === "number") {
        const v = clamp01(cmd.set_volume);
        apiState = {
          ...apiState,
          volume: v,
          muted: typeof cmd.set_muted === "boolean" ? cmd.set_muted : v <= 0.001,
        };
        lastKnownVolume = v;
        lastVolumeMode = "player_api";
      } else if (typeof cmd.set_muted === "boolean") {
        apiState = { ...apiState, muted: cmd.set_muted };
        lastKnownMuted = cmd.set_muted;
        lastVolumeMode = "player_api";
      }
    } else {
      const strictPlayerOnly = IS_MUSIC_SITE || isVkMusicOnly();
      if (typeof cmd.set_volume === "number") {
        const v = clamp01(cmd.set_volume);
        const appliedViaUi = await applyUiSliderVolume(v);
        if (appliedViaUi) {
          lastKnownVolume = v;
          lastKnownMuted = v <= 0.001;
          lastVolumeMode = "player_ui";
        } else if (!strictPlayerOnly && media) {
          // Only fall back to raw <video>/<audio> volume on non-music video pages with no slider
          media.volume = v;
          lastKnownVolume = v;
          lastVolumeMode = "media";
        }
      }
      if (typeof cmd.set_muted === "boolean") {
        const muteBtn = findMuteButton();
        const uiMuted = isMuteButtonMuted(muteBtn);
        if (muteBtn instanceof HTMLElement) {
          const curMuted = uiMuted !== null ? uiMuted : media ? media.muted : lastKnownMuted;
          if (curMuted !== cmd.set_muted) {
            muteBtn.click();
          }
          lastKnownMuted = cmd.set_muted;
          if (lastVolumeMode === "none") lastVolumeMode = "player_ui";
        } else if (!strictPlayerOnly && media) {
          media.muted = cmd.set_muted;
          lastKnownMuted = cmd.set_muted;
          lastVolumeMode = "media";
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

  function resolveCurrentVolume(media) {
    if (IS_YT && ytState) {
      lastKnownVolume = ytState.volume;
      lastKnownMuted = ytState.muted;
      lastVolumeMode = "player_api";
      return { volume: ytState.volume, muted: ytState.muted, mode: "player_api" };
    }
    if (HAS_MAIN_MUSIC_API && apiState && apiState.hasApi && typeof apiState.volume === "number") {
      lastKnownVolume = apiState.volume;
      lastKnownMuted = Boolean(apiState.muted);
      lastVolumeMode = "player_api";
      return { volume: apiState.volume, muted: Boolean(apiState.muted), mode: "player_api" };
    }
    const ctrl = findVolumeControl();
    const uiFrac = readSliderFraction(ctrl);
    const muteBtn = findMuteButton();
    const uiMuted = isMuteButtonMuted(muteBtn);
    if (uiFrac !== null) {
      const muted = uiMuted !== null ? uiMuted : media ? media.muted : uiFrac <= 0.001;
      lastKnownVolume = uiFrac;
      lastKnownMuted = muted;
      lastVolumeMode = "player_ui";
      return { volume: uiFrac, muted, mode: "player_ui" };
    }
    if (ctrl !== null && lastKnownVolume !== null) {
      const muted = uiMuted !== null ? uiMuted : media ? media.muted : lastKnownMuted;
      return { volume: lastKnownVolume, muted, mode: "player_ui" };
    }
    if (media) {
      const muted = uiMuted !== null ? uiMuted : Boolean(media.muted);
      const mode = IS_MUSIC_SITE || isVkMusicOnly() ? "none" : "media";
      return { volume: clamp01(media.volume), muted, mode };
    }
    return {
      volume: lastKnownVolume !== null ? lastKnownVolume : 1,
      muted: lastKnownMuted,
      mode: "none",
    };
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
    if (IS_YT || HAS_MAIN_MUSIC_API) {
      window.postMessage({ source: "pulsescope-ext-cmd", query: true }, window.location.origin);
    }
    const media = findActiveMedia();
    const hasPlayerControl =
      Boolean(ytState) ||
      Boolean(apiState && apiState.hasApi) ||
      Boolean(findVolumeControl());
    if (!media && !hasPlayerControl) {
      scheduleNext(1200);
      return;
    }
    const isPlaying = Boolean(media && !media.paused && !media.ended && media.readyState > 0);
    const volState = resolveCurrentVolume(media);
    const rep = readRepeatMode(media);

    try {
      const res = await chrome.runtime.sendMessage({
        type: "sync",
        payload: {
          site: siteLabel(),
          host: location.hostname,
          title: (document.title || "").slice(0, 200),
          volume: volState.volume,
          muted: volState.muted,
          volume_mode: volState.mode,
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
      if (res.command && !cmdInFlight) {
        cmdInFlight = true;
        try {
          await applyCommand(res.command, media);
        } finally {
          cmdInFlight = false;
        }
      }
      scheduleNext(isPlaying ? 220 : 900);
    } catch {
      scheduleNext(1800);
    }
  }

  void syncTick();
})();
