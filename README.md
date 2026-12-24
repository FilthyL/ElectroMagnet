<p align="center"><img src="public/icons/icon-512.webp" width="128" alt="ElectroMagnet logo"></p>
<h1 align="center">ElectroMagnet</h1>
<p align="center">A torrent client for Android and iPhone that downloads on the phone itself.</p>
<p align="center"><b><a href="https://github.com/FilthyL/ElectroMagnet/releases">Download for Android and iPhone</a></b></p>

![The list, a torrent, search and settings](docs/screens.webp)

<p align="center"><sub>All pictures show the app with sample torrents.</sub></p>

## What it can do

**Find and add**

- Search free films, music, books, games and software from the Internet Archive
- Add your own sources: any site that publishes a torrent feed
- Open magnet links and `.torrent` files, from anywhere on the phone
- Choose which files to download, before or during
- Follow a source, so that new items with your words are added by themselves

**Download fast, and steadily**

- See how many seeds there are, and how many you are connected to
- Every public torrent also asks a list of well-known trackers, to find more people. Private torrents never do
- **Max seeds:** connect to up to twice as many people. It's off by default, and suggests turning on a VPN first
- A speed and a time left that stay steady instead of jumping every second
- On Android, keeps going with the app closed, the screen off, or after the phone restarts. [iPhones allow less](#iphone)

**Stay in control**

- Pause and resume from the notification, on Android
- A queue: how many download at once, and which goes first
- Speed limits for everything, for one torrent, or only at night
- Only on Wi-Fi, only while charging, only over a VPN, and stop when the battery is low
- Stop seeding at a ratio, after a time, or as soon as it's complete
- Save to any folder you choose, also on a memory card

**Keep it tidy**

- Press and hold a torrent for its menu: play, open in another app, pause, limits, copy the magnet link, remove
- Sort, filter and search your list, pause everything, or select several
- See files, peers and trackers, add trackers, and check files again
- Rename torrents, move them to another folder, and save a copy of your list
- Share a file of your own as a new torrent
- Messy names like `Some.Film.1968.1080p-GRP` are shown as clean titles

![Choosing files, the menu, sorting, and the question before Max seeds](docs/control.webp)

### Every piece is a piece of the crystal

As parts of a torrent arrive, they light up in the crystal. When it's complete, the crystal is whole.

![The crystal at 8, 35, 90 and 100 percent](docs/crystal.webp)

### Black, grey or light

It follows your phone. Dark is pure black with clear glass, or grey with a switch in Settings.

![Black, grey and light](docs/looks.webp)

## How it works

- **Android:** the app has the whole torrent engine inside it, written in Rust. Nothing else is needed.
- **iPhone:** the same app with the same engine, but Apple doesn't allow torrent clients in the App Store, so you install it with a sideloading tool. Or run the engine on your computer and use the phone as a full-screen remote for it.

## Search

Tap **Search** and type. Results come from the [Internet Archive](https://archive.org): free films, music, books, games and software, nearly all available as torrents.
The engine does the searching; the page itself never contacts other sites. Archive torrents include every format of an item, so they can be large.

**Add your own sources.** Tap **+**, then **Search sources**, and paste a link to a site. If the site publishes a torrent RSS or Atom feed, the app finds it, and its torrents show up in your searches.
It searches what's in the feed, which on most sites is the newest items rather than the whole catalogue. Sites without a feed can't be added.

## Android

Download `electromagnet.apk` from the newest [release](https://github.com/FilthyL/ElectroMagnet/releases) on your phone, open it, and allow the install when Android asks. It needs Android 11 or newer to save to the public Downloads folder; on Android 10, files stay in the app's own folder.

Updates install over the old version and keep your list. Only beta 3 and older have to be uninstalled first, because they were signed with another key.

- Files are saved to **Downloads/ElectroMagnet**, or to a folder you choose in Settings. The app only gets access to that one folder. Files can be opened in any other app.
- Without a VPN, **Max seeds** also asks your router to let others connect to you. It never does that while a VPN is on.
- Downloads continue in the background, with a notification showing progress. Seeding only happens while the app is open or something is downloading.
- It uses mobile data if there's no Wi-Fi, unless you turn on **Wi-Fi only**.
- It connects to ordinary TCP peers, not to WebRTC or uTP ones.

## iPhone

Download the `.ipa` file from the newest iPhone [release](https://github.com/FilthyL/ElectroMagnet/releases) and install it with a sideloading tool, such as [AltStore](https://altstore.io), [SideStore](https://sidestore.io) or [Sideloadly](https://sideloadly.io), and your own Apple ID. With a free Apple ID, the app has to be refreshed with that tool every 7 days. It needs iOS 16.4 or newer.

It has everything the Android app has, with these differences:

- Files are saved to **On My iPhone → ElectroMagnet** in the Files app, or to a folder you choose in Settings, as long as it isn't in iCloud Drive. They aren't part of iCloud backups.
- **In the background**, iOS decides. Every app may go on for about half a minute after you leave it. From iOS 26 on, the app also asks iOS to let running downloads finish, with their progress on the Lock Screen and a button to stop them; iOS can end that at any time. Whatever is left carries on when you open the app again. There is no seeding in the background.
- While something is downloading and the app is open, the screen stays on.
- **VPN only** stops everything as soon as iOS reports that the VPN is gone. iPhone apps can't be tied to a VPN the way Android apps can, so use your VPN's own kill switch as well.
- It doesn't look for people on your own Wi-Fi, and **Max seeds** only means more connections: the app can't ask your router to let others connect to you. Both need a permission that Apple hardly ever gives.

## iPhone, with your computer

This way nothing has to be sideloaded, and downloads continue with the phone locked. You need [Rust](https://rustup.rs) and a C compiler on your computer. In this folder, run:

```bash
cargo run --release --manifest-path engine/Cargo.toml
```

1. Put your iPhone on the same Wi-Fi as the computer.
2. Point the iPhone Camera at the QR code shown in the terminal. Safari opens the app and signs you in.
3. To get an app icon: tap **Share**, then **Add to Home Screen**.
4. The Home Screen app keeps its own login, separate from Safari. In Safari, open **Settings → Get a pairing code**, then type that code into the Home Screen app.

If the phone can't connect, allow ElectroMagnet through your computer's firewall when it asks. You can also type the address the terminal shows (for example `http://192.168.1.20:8787`) into Safari, and paste the access key.

## Settings on the computer (environment variables)

| Variable | Default | What it does |
| --- | --- | --- |
| `PORT` | `8787` | Web port |
| `HOST` | `0.0.0.0` | Address to listen on. Use `127.0.0.1` to allow this computer only |
| `DOWNLOAD_DIR` | `./downloads` | Where files are saved |
| `DATA_DIR` | `./data` | Access key, sessions and torrent list |
| `ALLOWED_HOSTS` | (empty) | Extra host names you open the app by, comma separated |
| `TLS_CERT`, `TLS_KEY` | (empty) | Serve over HTTPS with your own certificate |
| `NAT_TRAVERSAL` | off | Set to `1` to let the client open a port on your router (UPnP) |

Adding `-- --reset-key` to the command makes a new access key and signs out every device.

## Security

These are the protections built in. The tests in `engine/tests` cover most of them.

- **Written in Rust.** The language rules out most of the memory errors that let data from strangers take over an app. A few parts underneath, such as the encryption, are written in C.
- **Sign-in.** A random 192-bit access key is created on first run and stored with owner-only file permissions. Sessions use `HttpOnly`, `SameSite=Strict` cookies. Pairing codes work once and expire after 10 minutes.
- **Brute force.** After 10 wrong guesses from one address, sign-in is locked for 15 minutes. There is also a global limit.
- **Other websites can't control it.** Every change needs a custom header and a matching `Origin` (CSRF protection). The server only answers to IP addresses, `localhost`, `*.local`, `*.ts.net` and `ALLOWED_HOSTS`, which blocks DNS-rebinding attacks.
- **No script injection.** Torrent names and file names are only ever shown as text, never as HTML. There is a strict Content-Security-Policy with no inline scripts. Downloaded files are served sandboxed, and only as media or downloads.
- **Malicious torrents.**
  - File paths are checked twice (when the torrent is added, and again in the storage layer), so nothing can be written outside the downloads folder.
  - Trackers, web seeds and "exact source" links that point at your own network are dropped.
  - Tracker and web seed requests over HTTP are checked against private IP ranges, including after DNS lookups and redirects, so a torrent can't use them to probe your router or other devices. UDP trackers are checked the same way. WebSocket trackers aren't used.
  - Public torrents also use eight well-known public trackers, to find people faster. Private torrents never do.
  - Peer addresses hard-coded into magnet links are ignored.
  - Uploads are limited in size, file count and piece size.
- **Search.** Built-in search only contacts `https://archive.org` and its subdomains, refuses redirects anywhere else, limits how much it reads, and strips anything typed down to plain words. Pictures are checked by their contents.
- **VPN only.** Torrents stop the moment the VPN is gone, and new connections are tied to it, so they can't go around it. The app still keeps in touch with the network that finds people without trackers (DHT) while torrents are stopped.
- **Your own sources.** Only public `https` addresses are contacted, and redirects are held to the same rule. Feeds are read without an XML parser, so there are no entities or includes to abuse, and they are limited in size. The link is stored on your computer and never sent back to the phone, in case it contains a personal key.
- **Android app.** The engine answers only inside the phone, and only to requests with a random key kept in the app's private storage. The page gets no access to the phone and can't open other addresses. Other apps can read a downloaded file only when you open it with them. Links from other apps only fill in the add screen; nothing downloads until you confirm.
- **iPhone app.** The same rules as the Android app. When iOS has closed the engine's connections in the background, it starts again with a new key, so another app that took its place can't use the old one.

**Please don't** port-forward this app to the internet. To use it away from home, use a private network such as Tailscale (`*.ts.net` names are already allowed).
Torrenting shares your IP address with other peers; that's how the protocol works.
Only download things you have the right to download.

## Build the Android app

You need [Rust](https://rustup.rs), a JDK, and the Android SDK with NDK 27.2.12479018. Add the two kinds of phone to Rust:

```bash
rustup target add aarch64-linux-android armv7-linux-androideabi
```

Then, in `android/`:

```bash
./gradlew assembleRelease
```

The app is written to `android/app/build/outputs/apk/release/app-release.apk`.

Without your own signing key the app is signed with that computer's debug key. That's fine for your own phone, but Android only accepts updates signed with the same key. `android/app/build.gradle` explains how to use your own.

## Build the iPhone app

You need a Mac with Xcode 26 or newer and [Rust](https://rustup.rs). In this folder, run:

```bash
ios/package.sh ElectroMagnet.ipa
```

`ios/prepare.sh` builds the engine, downloads [XcodeGen](https://github.com/yonaskolb/XcodeGen), checks it against a fixed checksum, and creates the Xcode project. `ios/simulator/build.sh` and `ios/simulator/run.sh` test the app in a simulator.

## Licence

ElectroMagnet is open source under the [MIT licence](LICENSE).

It's built on [librqbit](https://github.com/ikatson/rqbit) and other open-source software. Their licences are in the app under **Settings → Licences**.
