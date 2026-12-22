package app.electromagnet;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertThrows;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

public class ServerAddressTest {
    private static String origin(String text) throws Exception {
        return ServerAddress.parse(text).origin;
    }

    private static ServerAddress.Problem problem(String text) {
        return assertThrows(text, ServerAddress.AddressException.class, () -> ServerAddress.parse(text)).problem;
    }

    @Test
    public void fillsInWhatPeopleLeaveOut() throws Exception {
        assertEquals("http://192.168.1.20:8787", origin(" 192.168.1.20 "));
        assertEquals("http://192.168.1.20:9000", origin("192.168.1.20:9000/"));
        assertEquals("http://my-mac.local:8787", origin("My-Mac.local"));
        assertEquals("https://box.example.com", origin("https://box.example.com/anything"));
    }

    @Test
    public void readsTheKeyFromAFullLink() throws Exception {
        String key = "abcdefghijklmnopqrstuvwxyz_-0123";
        assertEquals(key, ServerAddress.parse("http://10.0.0.5:8787/#key=" + key).key);
        assertNull(ServerAddress.parse("http://10.0.0.5:8787/#key=short").key);
    }

    @Test
    public void plainHttpIsOnlyForLocalAddresses() {
        for (String s : new String[]{"example.com", "http://8.8.8.8", "172.32.0.1", "100.128.0.1", "192.168.1.1.evil.com", "local.evil.com"}) {
            assertEquals(s, ServerAddress.Problem.INSECURE, problem(s));
        }
    }

    @Test
    public void refusesNonsense() {
        for (String s : new String[]{"", "   ", "javascript://x/%0aalert(1)", "file:///etc/hosts", "http://", "http://a@10.0.0.1", "10.0.0.1:99999", "10.0.0.999", "a b"}) {
            assertEquals(s, ServerAddress.Problem.INVALID, problem(s));
        }
    }

    @Test
    public void ownsOnlyItsOwnPages() throws Exception {
        ServerAddress a = ServerAddress.parse("192.168.1.20");
        assertTrue(a.owns("http://192.168.1.20:8787/#add=x"));
        assertFalse(a.owns("http://192.168.1.20:87871/"));
        assertFalse(a.owns("http://192.168.1.20:8787.evil.com/"));
        assertFalse(a.owns("https://192.168.1.20:8787/"));
        assertFalse(a.owns(null));
    }
}
