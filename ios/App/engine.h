// The engine's calls, see engine/src/ios.rs. Texts it returns are freed with
// electromagnet_free, and may be null.

#include <stdbool.h>

/// Gives the path of a chosen folder, made with electromagnet_text, or null if it can't be reached.
typedef char *_Nullable (*electromagnet_find)(const char *_Nonnull folder);

/// Starts it and returns {port, key}, or {error}.
char *_Nullable electromagnet_begin(const char *_Nonnull data, const char *_Nonnull downloads, electromagnet_find _Nonnull find);
/// Repairs it if iOS closed its connections, and returns the same as above. Takes a moment.
char *_Nullable electromagnet_check(void);
/// What it is doing, or null while it is starting.
char *_Nullable electromagnet_activity(void);
/// New torrents go to this folder from now on. An empty one means the normal folder.
void electromagnet_choose(const char *_Nonnull folder, const char *_Nonnull label);
/// Why nothing may run right now: "wifi", "vpn", "charging" or "battery". Empty if all is well.
void electromagnet_hold(const char *_Nonnull reason);
/// Whether a VPN is on.
void electromagnet_vpn(bool on);
char *_Nullable electromagnet_text(const char *_Nonnull text);
void electromagnet_free(char *_Nullable text);

#ifdef TESTING
/// Closes the engine's address without telling it, the way iOS does.
void electromagnet_lose_connections(void);
#endif
