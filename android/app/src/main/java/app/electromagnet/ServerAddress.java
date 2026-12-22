package app.electromagnet;

import java.net.URI;
import java.net.URISyntaxException;
import java.util.Locale;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/** The address of the computer running Electromagnet, checked before it is used. */
final class ServerAddress {
    static final int DEFAULT_PORT = 8787;

    enum Problem { INVALID, INSECURE }

    static final class AddressException extends Exception {
        final Problem problem;

        AddressException(Problem problem) {
            super(problem.name());
            this.problem = problem;
        }
    }

    private static final Pattern KEY = Pattern.compile("^key=([A-Za-z0-9_-]{20,100})$");
    private static final Pattern IPV4 = Pattern.compile("^(\\d{1,3})\\.(\\d{1,3})\\.(\\d{1,3})\\.(\\d{1,3})$");
    private static final Pattern NAME = Pattern.compile("^[a-z0-9]([a-z0-9.-]*[a-z0-9])?$");

    /** For example "http://192.168.1.20:8787", with no path. */
    final String origin;
    /** The access key, when a full link from the terminal was pasted. */
    final String key;

    private ServerAddress(String origin, String key) {
        this.origin = origin;
        this.key = key;
    }

    static ServerAddress parse(String text) throws AddressException {
        String input = text == null ? "" : text.trim();
        if (input.isEmpty() || input.length() > 300) throw new AddressException(Problem.INVALID);
        if (!input.contains("://")) input = "http://" + input;

        URI uri;
        try {
            uri = new URI(input);
        } catch (URISyntaxException e) {
            throw new AddressException(Problem.INVALID);
        }
        String scheme = String.valueOf(uri.getScheme()).toLowerCase(Locale.ROOT);
        String host = uri.getHost() == null ? "" : uri.getHost().toLowerCase(Locale.ROOT);
        boolean secure = scheme.equals("https");
        if (!secure && !scheme.equals("http")) throw new AddressException(Problem.INVALID);
        if (uri.getRawUserInfo() != null || !NAME.matcher(host).matches()) throw new AddressException(Problem.INVALID);
        if (host.matches("[0-9.]+") && !isIpv4(host)) throw new AddressException(Problem.INVALID);

        int port = uri.getPort();
        if (port == 0 || port > 65535) throw new AddressException(Problem.INVALID);
        if (!secure && !isLocal(host)) throw new AddressException(Problem.INSECURE);
        if (port == -1 && !secure) port = DEFAULT_PORT;
        boolean usual = port == -1 || port == (secure ? 443 : 80);

        String fragment = uri.getRawFragment();
        Matcher m = KEY.matcher(fragment == null ? "" : fragment);
        return new ServerAddress(scheme + "://" + host + (usual ? "" : ":" + port), m.matches() ? m.group(1) : null);
    }

    /** True only for pages on this exact scheme, host and port. */
    boolean owns(String url) {
        return url != null && (url.equals(origin) || url.startsWith(origin + "/"));
    }

    private static boolean isIpv4(String host) {
        Matcher m = IPV4.matcher(host);
        if (!m.matches()) return false;
        for (int i = 1; i <= 4; i++) if (Integer.parseInt(m.group(i)) > 255) return false;
        return true;
    }

    /** Home network, this phone, or a private network such as Tailscale. */
    private static boolean isLocal(String host) {
        if (!isIpv4(host)) {
            return !host.contains(".") || host.endsWith(".local") || host.endsWith(".ts.net");
        }
        String[] p = host.split("\\.");
        int a = Integer.parseInt(p[0]);
        int b = Integer.parseInt(p[1]);
        return a == 10 || a == 127 || (a == 192 && b == 168) || (a == 172 && b >= 16 && b <= 31)
                || (a == 100 && b >= 64 && b <= 127) || (a == 169 && b == 254);
    }
}
