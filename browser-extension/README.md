# PulseScope Bridge (расширение для браузера, v1.1.0)

Связывает PulseScope напрямую с ползунком громкости или внутренним API **внутри самих веб-плееров** (Яндекс Музыка Web, Spotify Web, YouTube, YouTube Music, Twitch, VK Музыка, SoundCloud, Звук, Apple Music, Deezer, Tidal, Bandcamp и др.), не подменяя громкость всей вкладки или браузера.

## Установка / обновление (Chrome / Thorium / Edge / Brave / Opera)

1. Откройте `chrome://extensions` (или `thorium://extensions`, `edge://extensions`).
2. Включите **Режим разработчика** (Developer mode).
3. Если ставите впервые — нажмите **Загрузить распакованное расширение** и выберите папку `browser-extension`.
4. Если обновляете существующее — нажмите значок **Обновить** на карточке **PulseScope Bridge** и перезагрузите вкладки с плеерами (`F5`).

## Как работает управление громкостью

- **API плеера** (`youtube-main.js`, `music-main.js`): YouTube, YouTube Music (`ytmusic-player-bar.playerApi_` + синхронизация `#volume-slider`), классическая Яндекс Музыка (`externalAPI`), VK Музыка (`getAudioPlayer()`), Deezer (`dzPlayer`).
- **Ползунок плеера** (`content.js` с поддержкой Shadow DOM и автонаведения на скрытый поповер): новая React-версия Яндекс Музыки, Spotify Web (`[data-testid="volume-bar"]`), Twitch, SoundCloud, Apple Music, Звук, Tidal и др.
- На музыкальных сайтах расширение **не подменяет** `audio.volume` в обход ползунка плеера, если слайдер временно не найден.

## Безопасность

- Работает исключительно локально через `http://127.0.0.1:47321`.
- PulseScope принимает запросы только от расширений браузера (`chrome-extension://` / `moz-extension://`) и отклоняет запросы от обычных сайтов.
