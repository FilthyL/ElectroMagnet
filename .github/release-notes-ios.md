ElectroMagnet for iPhone, now with the same engine and features as the Android beta. Torrents download on the phone itself, with no computer needed.

**New since the last iPhone version**

- A new engine, written in Rust. The app is much smaller, and downloads start and run faster
- Choose which files of a torrent to download, before or during
- A queue: set how many download at once, and which goes first
- Stop seeding at a ratio, after a time, or as soon as it is complete
- Run only on Wi-Fi, only while charging, or only over a VPN, and stop when the battery is low
- Other speed limits at night, and limits for a single torrent
- Press and hold a torrent for its menu. Sort, filter and search your list, pause everything, or select several
- Choose the folder for your downloads, anywhere on your iPhone
- See how many seeds and peers there are, and which trackers and people. It also finds more of them, and shows a steady speed
- Max seeds, in Settings: up to twice as many connections. Best with a VPN
- Check files again, rename torrents, and move them to another folder
- Share a file of your own as a torrent, save `.torrent` files, and save a copy of your list
- Follow a source: new items with your words are added by themselves
- On iOS 26 or newer, the app asks iOS to finish running downloads in the background, with their progress on the Lock Screen

**In the background:** iOS decides how long the app may go on. Before iOS 26 that is about half a minute after you leave the app or lock the phone. On iOS 26 or newer it can be much longer, but iOS can end it at any time. Whatever is left carries on when you open the app again. Seeding only happens while the app is open.

**Only over a VPN:** everything stops as soon as iOS reports that the VPN is gone, but iPhone apps can't be tied to a VPN. Use your VPN's own kill switch as well.

**To install:** Apple doesn't allow torrent clients in the App Store, so you need a sideloading tool, such as [AltStore](https://altstore.io), [SideStore](https://sidestore.io) or [Sideloadly](https://sideloadly.io), and your own Apple ID. Download the `.ipa` file below and open it with that tool. Installing it over the last version keeps your list and your files. With a free Apple ID, the app stops opening after 7 days unless you refresh it with the same tool. It needs iOS 16.4 or newer.

This is an early beta. It was tested in an iPhone simulator, not on a real iPhone. Downloading in the background with iOS 26 can't be tried in a simulator, so that part is untested. ElectroMagnet is open source under the MIT licence.
