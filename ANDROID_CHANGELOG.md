# ytm-rs for Android: changelog

Every Android build of [ytm-rs](https://github.com/grapedjuice/ytm-rs) gets its own release, newest first. CI reads the version at the top of this file, so a new version heading here becomes a new release. Each APK installs over the one before it.

## [1.3.1] - 2026-12-09

### Your devices
- Found again on Android: your other devices, Chromecast and AirPlay speakers are looked for through Android's own network discovery. On Android 17 the app's own listener heard nothing but itself, so no other device or speaker was ever found.
- No multicast lock held anymore: Android's discovery does that work.
- Found even where the router keeps discovery from Wi-Fi devices: when the app starts and when Play on opens, it asks each address on your home network directly, once, for your other devices (port 47130) and Chromecasts. Not on a timer.
- No crash when a second copy of the app opens (another task, the widget): the running one comes to the front.
- Phones, tablets and TVs look for your other devices whenever you're signed in: no setting to find and turn on first. (On a computer it's still Settings › Playback › Find speakers on your network, which Windows' firewall asks about.)
- Play on always has its Your devices section. With none found it says why: not signed in, the setting off on a computer, still looking (and what it takes: the same Wi-Fi, the same account, the app open), or what went wrong.

## [1.3.0] - 2026-12-09

### Android TV and Google TV
- The app runs on TVs: it's on the TV's home screen with its own banner, and works with the remote.
- A layout of its own, made for the remote: a menu down the left (Home, Search, Library, Playing, Settings) and one screen at a time of big tiles in rows. Up and down move between rows, left and right along one, and Left from a screen's edge goes back to the menu. Coming back to a screen puts the ring where it was.
- Playing fills the screen, over your theme's now-playing background: the cover, the song and the time, with Like, previous, play, next and Play on in one row under it, and Lyrics and Up next below. Lyrics, Up next and Play on each open a screen of their own, with the cover and song still beside them. Elsewhere, a strip along the bottom shows what's playing, and OK on it opens Playing.
- Play on works from the TV as on a phone: move what plays to the TV, to your other devices or to a speaker, and while another of your devices plays, the TV's buttons control it.
- Albums, playlists and artists open as one big page each, with Play and Shuffle and their songs one per row.
- Settings shows its categories down the left and the one the ring is on beside them.
- A new banner on the TV's home screen: the smiley and "Music" in one red badge, sharp at 4K and kept clear of the rounded corners launchers draw (Google TV's and Nimbus's).
- The remote's arrows move between buttons, with a ring around the one you're on, and the page scrolls to follow it. OK presses it, and Back goes back as on a phone.
- Text boxes wait for OK: moving over the search box doesn't open the keyboard, and OK on it starts typing.
- The remote's play/pause, next and previous buttons control the music, in the app and out of it. Fast-forward and rewind skip 10 seconds.
- In Settings, the arrows stay in Settings until Back closes it, and the ring only lands on things OK can press (not on the progress line).
- Smooth where it's watched, light elsewhere: Playing draws every frame the screen shows (60 Hz, or 120 where the TV offers it to apps and Settings › Appearance › High refresh rate is on), and the other screens redraw while music plays only as often as the progress line needs.
- No mini player or app-icon settings on a TV: nothing floats over a TV's other apps, and its home screen shows the banner.

### Phones and TVs
- Music is played at the rate Android's own audio mixer runs at (most often 48 kHz, as YouTube's audio), so it isn't resampled twice on the way: less work for the phone or TV with every song.
- Settings no longer lists Keyboard shortcuts or Discord on Android: neither works without a PC. (Discord's setting is kept for your PCs, as it syncs.)
- When YouTube asks to confirm the connection isn't a bot, as it often does over a VPN, the song now says so and what to do (turn the VPN off, or leave ytm-rs out of it with your VPN app's split tunneling), instead of "Permission denied". The app also no longer downloads PC tools it can't run on Android in that case.
- An Android TV APK beside the phone one (`ytm-rs-android-tv-<version>-armv7.apk`): 32-bit, for TVs and TV boxes that run 32-bit Android, as many do. It updates to the TV APK.

## [1.2.3] - 2026-12-09

### YTM Windows Companion
- Each release now has the app for Windows beside the APK: `ytm-windows-comp-<version>.zip`, with the same version number. Unzip it anywhere and run `ytm-rs.exe`.
- It's the same app as on your phone, so your PC joins Your devices and settings sync when it's signed in to the same Google account.
- It keeps its settings in a `data` folder beside it, apart from an installed ytm-rs, and updates itself from these releases.

### Home-screen widget
- Laid out better at every size: bigger text and buttons on larger widgets, and a fourth layout for big widgets on tablets.
- Every size shows the cover now, the narrow one too.
- Only the cover opens the app, as in the floating player, so a tap that misses a button doesn't.

### App icons
- Eight new icons in Settings › App icon: Neon, Sunset, Headphones, Cassette, Mono, Ocean, Heart and Pixel.
- Your own picture: pick any picture, and the app asks your home screen to add an icon showing it. Pick another to change it. Android doesn't let apps change their app-drawer icon to a picture, so the drawer keeps the icon picked above.

## [1.2.2] - 2026-12-09

### Home-screen widget
- A Now playing widget for your home screen: long-press the home screen, tap Widgets, and find YT Music.
- It shows the song, the artist and the cover, with previous, play/pause and next, on a card tinted with the cover's color.
- It fits its size: two cells wide it shows the song over the buttons, four wide adds the cover, and taller gives the cover more room.
- Tap the song to open the app. While the app is closed the widget keeps the last song, and its buttons open the app.
- It only redraws when the song or play/pause changes, so it costs no battery in between.

## [1.2.1] - 2026-12-09

### Visualizer
- Settings › Appearance › Visualizer has new options once it's on: style, colors, height and opacity.
- Styles: Bars (as before), Mirror (low notes in the middle, spreading out to both sides), Wave (one smooth wave, filled below), Segments (like a level meter) and Peaks (bars with caps that drop slowly).
- Cover colors takes the visualizer's colors from the playing song's cover, up to three of them across the screen, and fades to the next song's colors when it changes. Accent color keeps the one color, as before.
- Height goes from 10% to 46% of the screen, and opacity from faint to solid.

## [1.2.0] - 2026-12-09

### Hearts on song rows
- A page's hearts all show at once as it opens. Before, they popped in one by one while the app asked YouTube Music about each song.
- Liking a song from its row fills the heart red with a little pop, the same as the heart in the player bar. Liked songs show a red heart in every list.

## [1.1.7] - 2026-12-09

### Your devices, like Spotify Connect
- Your phone, tablet and other devices running this app find each other when they're signed in to the same Google account and on the same Wi-Fi. Turn on Settings › Playback › Find speakers on your network on each of them.
- They show up in the Play on menu under Your devices, each with what it's playing. Tap one to move the music there: it carries on from the same spot, with your queue.
- The device you moved it from becomes a remote. It shows the other device's song, time, queue, volume, shuffle and repeat. Picking a song, play/pause, skipping, dragging the seek bar, changing the queue, volume, shuffle and repeat all happen on the device that plays. The lock screen, the notification and your earbuds control it too.
- A device where nothing has played for a minute becomes a remote by itself when another of your devices plays. Open the app on your phone while the tablet plays, and the phone shows and controls the tablet.
- While another device plays, the Play on button lights up with a cast icon. Pick one of this device's own outputs, or tap Play here on the other device's row, to bring the music back.
- Only the device that plays scrobbles, so songs aren't counted twice.
- Your phone's volume buttons still change the phone's own volume. Use the volume slider in the app for the other device.
- Play and pause in Android's media panel and on the lock screen control the other device too, as skip, previous and the seek bar already did.

### Your settings on all your devices
- Settings follow your Google account: change one on any device, from anywhere, and your other devices take it the next time the app opens there.
- They're kept in a private playlist on your account named "ytm-rs settings". The app hides it from your library, but YouTube Music's website and the desktop app show it. Please don't edit or delete it.
- What syncs: theme, accent and backgrounds, playback options, crossfade and gapless, the equalizer, stereo and reverb, lyrics settings, explicit songs, content language and country, podcasts and comments, the start page, pinned playlists and dislike settings.
- What stays on each device: its window, output device, volume, downloads folder, tray and start-up, Find speakers on your network, and your Last.fm and ListenBrainz sign-ins.
- If a setting changed on two devices, the newest change wins. A device that syncs for the first time takes your account's settings instead of putting its own over them.
- It checks once, as the app opens. Changes you make go up within about 30 seconds, or as you leave or close the app. Nothing runs in the background in between.

### Output devices
- Play on lists only outputs that play music, each once, by a clear name: Built-in speaker, Wired headphones, and your Bluetooth, USB and HDMI devices by their names.
- Picking one plays there. Before, a pick could land on the earpiece or a headset's call line, or not move the sound at all.

### App icon
- Settings › App icon now changes the app's icon on your home screen and in the app drawer. Before, picking one did nothing on Android.
- After this update, your home-screen icon may need adding again once, from the app drawer. Some launchers close the app when the icon changes.

### Fixes
- The ring that spreads from the play button when you tap it is drawn in full. On phones it was cut off at the bottom of the player bar.

## [1.1.6] - 2026-12-08

### Updates from this app's own releases
- Settings › Updates now checks the releases of ytm-rs for Android, not those of the desktop app. When a new version is out, Download gets its APK, and the release notes link opens this app's releases.
- Settings › About and Updates show this app's version (1.1.6), not the desktop app's (0.4.1).
- The Stable/Nightly choice is gone: there are no nightly Android builds.
- 1.1.5 and earlier still look at the desktop app's releases, so install this version by hand. From here on, the app tells you about new versions itself.

### Music video quality
- A video's quality shows as YouTube names it. A letterboxed music video in 1080p said "960p" (its picture's height), and other qualities were off the same way.
- The quality you pick plays as YouTube means it: a portrait 1080p video no longer counts as taller than 1080p and drops to a lower quality.

## [1.1.5] - 2026-12-08

### Import playlists from other services
- The import page now takes playlist links from Deezer, Apple Music and Tidal, not only Spotify. Paste a share link and the songs are matched on YouTube Music, as before.
- Apple Music: playlists shared by link. A playlist that's only in your library needs Share Playlist › Copy Link first. Very long playlists show only their first part on the share page, and the import page says how many of how many it can copy.
- Tidal: the first 50 songs of a public playlist. For a longer one, the import page says how many of how many it can copy.
- Any other service (Amazon Music and others): paste a list of songs, one "Artist - Title" a line, or open a CSV or text file exported from TuneMyMusic, Soundiiz, Exportify or iTunes.

### Opening files
- Android gets a file picker. It opens the song list to import, and also files to upload and pictures for your playlists, which did nothing on Android before.

### Made for touch
- Now playing's cover has no buttons over it anymore. Tap it to play or pause, swipe left for the next song and right for the previous one.
- The visualizer runs at your screen's full refresh rate, its bars gliding smoothly between measurements.
- Every song row shows its heart, empty until you like the song, instead of only under a mouse pointer.
- Tapping the video in Now playing brings up the same controls as full screen along its bottom: play, the timeline, volume (when there's room), quality, mini player and full screen.

## [1.1.4] - 2026-12-08

### Scrolling, finally smooth
- Scrolling no longer slows down when your finger lands on a song, album or playlist card. A swipe that started on a card was handled like a tap-and-hold on it, which held the page back. Cards also no longer light up under a passing swipe.
- A glide runs at your screen's full refresh rate (120 Hz) the whole way. Before, frames dropped to 60 Hz the moment your finger lifted.
- Swiping up or down while on a row of cards scrolls the page the same as anywhere else, with the same glide.
- The app tells Android how much work each frame takes (Android 13 and up), so the phone stays fast enough for 120 Hz during a glide too.
- The app is built with full optimization, so each frame takes less work.

### Frame stats
- A third line shows where each frame's time goes (building the screen, shapes, drawing), how many frosted panels it drew, and whether Android is taking the app's performance hints.

## [1.1.3] - 2026-12-07

### Scrolling
- A flick glides the way it does in other Android apps: as far, for as long, and slowing down the same way. A swipe that speeds up at the end flings at its end speed, and a finger that rests before lifting no longer sends the list gliding.
- Touching a gliding list stops it right away.
- The glide stays even when a frame comes late, and a frame that runs a little long no longer drops the screen to half its refresh rate.

## [1.1.2] - 2026-12-07

### Phone player bar
- Output device, queue and mini player buttons next to ♡, as on tablets. The output menu opens upward; the queue opens now playing on Up next.

### Mini player
- Settings › Mini player › Stop music when closed. On (as before): ✕ on the mini player closes the app and the music stops. Off: ✕ closes only the mini player and the music keeps playing.

## [1.1.1] - 2026-12-07

### Edge-to-edge, everywhere on phones
- The dark band behind the top bar while you scroll now reaches the very top of the screen, behind the camera, instead of stopping below it.
- Settings does too, and its top corners are square on phones, so it runs edge to edge.

### Fixes
- The play triangle in the phone's player bar is centered on its button again (it sat slightly to the right).
- Output devices are listed once each: Android reports every device several times (once for each way it can play), so the list showed the same tablet or headphones many times over.

## [1.1.0] - 2026-12-07

### ☰ menu instead of bottom tabs (phones)
- Home, Explore, Library, Listen together and Settings moved into a drawer that slides in from the left when you tap ☰ at the top left (where the back arrow was; Android's back gesture still goes back).
- The drawer's rows slide in one after another, the page behind dims, and a tap beside it, a swipe to the left, or the back gesture closes it.
- The bottom of the screen is now only the player, a little slimmer than before.

### Settings on phones
- Rows no longer overlap: switches stay on the right, while dropdowns, buttons and sliders get their own line under the title and description.
- Larger titles and descriptions, shown in full instead of cut off.
- Settings uses the whole height of the screen and no longer covers the player.

### Now playing transition
- The cover that slides up now sits exactly where the real one appears, so the hand-over at the end of the slide no longer jumps.

### Frame stats
- Settings › Appearance › Show frame stats: a small meter at the top of the screen with frames per second, how long each frame takes and how many come late, to pin down what makes scrolling stutter.

## [1.0.3] - 2026-12-07

### Smooth motion
- Every frame now starts on the screen's refresh signal (Android's Choreographer, as Android's own apps use), so each frame comes exactly one refresh after the last. Before, frames could be drawn back to back and then shown a refresh apart: scrolling, its momentum and sliding screens moved almost nothing in one frame and twice as far in the next. That's what made scrolling and the now-playing transition look jagged, even at 120 Hz.
- Your finger's position is taken at each frame's refresh moment (measured slightly in the past, like Android does), instead of whenever a touch event happened to arrive, so dragging moves the page the same amount every frame.

## [1.0.2] - 2026-12-07

### Edge-to-edge on phones
- The app now fills the whole screen, like Spotify: the background (and now playing's) reaches all the way to the top, behind the camera, instead of stopping at a black strip there.
- The search bar, buttons and text stay just below the camera, where nothing covers them.

### Now playing on phones
- Opening and closing it is smooth: while it slides, only the backdrop, cover and title move with it. The heavier parts (the video or animated cover, the lyrics) start once it's up and fade in, instead of all starting mid-slide.
- A roomy top instead of buttons piled on each other: the close arrow on the left, ⋯ on the right, the Song/Video switch between them, and under them a tab bar (Lyrics, Up next, Related) with a pill that slides to the tab you pick. Tap the chosen tab again for just the artwork. The full-screen button is gone on phones, since the app already fills the screen.
- The song's title uses the whole width under the cover instead of being cut off at the cover's width.
- Tablets are unchanged.

## [1.0.1] - 2026-12-07

### Phone player bar
- The bar at the bottom now has every control, in two rows: the song and ♡ on top, and shuffle, previous, play/pause, next and repeat centered underneath. Before, only ♡, play/pause and next fit.
- Play/pause sits on a filled disc in the middle, with the same squish, spring and ripple.
- Shuffle and repeat light up in your accent color with a dot underneath while on. Repeat shows when it's repeating one song.
- Every button gives a little squish when pressed, and the skips flick in their direction.

## [1.0.0] - 2026-12-07

The first numbered Android release. It covers everything this port adds to the desktop app (upstream ytm-rs 0.4.1, commit `8829632`).

### Runs natively on Android
- The whole Rust app is built as a native Android library (`arm64-v8a`, Android 8.0 / API 26 and up) inside a NativeActivity APK. There's no emulator, no web view player and no Electron. The same egui interface and the same rodio audio engine run as on desktop.
- Desktop-only parts (system tray, global hotkeys, the desktop sign-in window, native file dialogs) are swapped for Android counterparts, or left out where Android has none.
- QuickJS bindings are generated for Android; OpenSSL is bundled and uses Android's own trusted certificates.
- The app keeps running in the background. Playback, the queue, autoplay and media buttons all keep working with the screen off or another app open (patched winit and eframe keep the app's logic running without a window).

### Google sign-in
- Sign in with your Google account in an in-app sign-in screen (Android's WebView, with its own user agent so Google accepts it). Your library, likes and playlists sync as on desktop.

### Android media controls
- The song shows in Android's media panel, on the lock screen and as a media notification, with its cover, title, artist and progress.
- Play/pause, next, previous, seeking, shuffle and repeat work from there, from earbuds and from Bluetooth devices, and stay in sync with the app.

### Floating mini player
- A real floating window over other apps, like Spotify's and YouTube's (needs "Display over other apps").
- Drag it anywhere. Resize it freely from the corner or with a pinch, and it switches between a slim strip, a two-row player and a square card as its shape changes.
- Previous, play/pause, next, like, shuffle and repeat all work from it and stay in sync with the app and your earbuds.
- Tap the cover to open the app. ✕ closes the app and stops the music.
- Optionally shows by itself when you leave the app while something's playing (Settings › Mini player › Show when leaving the app).
- Its buttons take the color picked in Settings › Appearance › Mini player color.

### Phone layout
- On phones (portrait, under 600 dp wide), the app uses a phone layout like Spotify's: a bottom tab bar (Home, Explore, Library, Search), a slim player bar above it, and no sidebar.
- Shelves fit the screen with cards that peek past the edge, song lists fill the width, the library shows two per row, and album, playlist and artist headers stack.
- Tablets and landscape keep the full desktop-style layout, scaled to fit.

### Display
- Full screen like Spotify: the status bar hides, and a swipe shows it for a moment. You can turn it back on in Settings › Appearance › Show status bar.
- 120 Hz (or your screen's fastest rate), with a toggle between that and 60 Hz in Settings › Appearance › High refresh rate.
- Pages stay clear of display cutouts and the navigation bar.

### Touch
- Smooth scrolling: touch input is resampled the way Android's own views do it, with a frame every refresh while your finger is down, so scrolling tracks the finger and momentum carries on without stutter. Lists rubber-band at the ends.
- The back gesture works: it leaves the mini player, closes whatever's in front (now playing, menus, dialogs), then goes back a page.
- Anything that appears on hover on desktop shows on touch: now playing's Lyrics, Up next and Related tabs, the video controls, and the mini player's buttons.

### Color wheel
- Settings › Appearance › Mini player color: a color wheel like Procreate's, with a brightness bar and a hex field, your last five colors, and presets from popular apps (Spotify green, YouTube Music red, Apple Music pink, SoundCloud orange, and more).

### Animations
- Play/pause squishes under your finger and springs back past its size, with a ring spreading from the tap.
- Previous and next flick in their direction. Shuffle and repeat pop, and their dots grow in.
- A new song slides in, with a small overshoot, from the side you skipped to: in the player bar, the phone's bar, now playing's cover and the floating player. It does the same when you skip from earbuds or the notification.
- Now playing's cover sits back a little while paused and springs forward when playing.
- Phone tabs: a pill slides over to the tab you pick, and its icon bounces.
- The heart pops when you like a song.
- The floating player grows in and fades out. Its buttons squish and spring back, and play/pause and the heart pop.
