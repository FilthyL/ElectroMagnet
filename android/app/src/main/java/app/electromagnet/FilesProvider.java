package app.electromagnet;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import android.webkit.MimeTypeMap;

import java.io.File;
import java.io.FileNotFoundException;
import java.io.IOException;
import java.util.List;
import java.util.Locale;

/** Read-only access to one downloaded file at a time, for the app you chose to open it with. */
public class FilesProvider extends ContentProvider {
    private static final String AUTHORITY = "app.electromagnet.files";

    /**
     * The link for a downloaded file, or null if it isn't one. `file` is its path
     * inside the downloads folder, or a chosen folder and the path in there on
     * two lines.
     */
    static Uri uriFor(Context context, String file) {
        Uri.Builder link = new Uri.Builder().scheme("content").authority(AUTHORITY);
        int line = file.indexOf('\n');
        if (line < 0) return find(context, file) == null ? null : link.appendPath(file).build();
        Uri uri = link.appendPath(file.substring(line + 1)).appendPath(file.substring(0, line)).build();
        try (ParcelFileDescriptor there = openChosen(context, uri)) {
            return there == null ? null : uri;
        } catch (IOException | RuntimeException e) {
            return null;
        }
    }

    /** Null if this isn't about a file in a chosen folder. */
    private static ParcelFileDescriptor openChosen(Context context, Uri uri) throws FileNotFoundException {
        List<String> parts = uri.getPathSegments();
        return parts.size() == 2 ? ChosenFolder.read(context, parts.get(1), parts.get(0)) : null;
    }

    private static File find(Context context, String path) {
        if (path == null) return null;
        try {
            File root = Engine.downloads(context).getCanonicalFile();
            File file = new File(root, path).getCanonicalFile();
            return file.getPath().startsWith(root.getPath() + File.separator) && file.isFile() ? file : null;
        } catch (IOException e) {
            return null;
        }
    }

    private File find(Uri uri) {
        return uri.getPathSegments().size() == 1 ? find(getContext(), uri.getLastPathSegment()) : null;
    }

    @Override
    public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        if (!"r".equals(mode)) throw new FileNotFoundException();
        ParcelFileDescriptor chosen = openChosen(getContext(), uri);
        if (chosen != null) return chosen;
        File file = find(uri);
        if (file == null) throw new FileNotFoundException();
        return ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY);
    }

    @Override
    public String getType(Uri uri) {
        String path = uri.getPathSegments().isEmpty() ? "" : uri.getPathSegments().get(0);
        String type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(path.substring(path.lastIndexOf('.') + 1).toLowerCase(Locale.ROOT));
        return type == null ? "application/octet-stream" : type;
    }

    @Override
    public Cursor query(Uri uri, String[] projection, String selection, String[] args, String order) {
        MatrixCursor cursor = new MatrixCursor(new String[]{OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE});
        File file = find(uri);
        if (file != null) cursor.addRow(new Object[]{file.getName(), file.length()});
        else try (ParcelFileDescriptor chosen = openChosen(getContext(), uri)) {
            String path = uri.getPathSegments().get(0);
            if (chosen != null) cursor.addRow(new Object[]{path.substring(path.lastIndexOf('/') + 1), chosen.getStatSize()});
        } catch (IOException | RuntimeException e) {
            // Nothing to tell about it.
        }
        return cursor;
    }

    @Override
    public boolean onCreate() {
        return true;
    }

    @Override
    public Uri insert(Uri uri, ContentValues values) {
        throw new UnsupportedOperationException();
    }

    @Override
    public int delete(Uri uri, String selection, String[] args) {
        throw new UnsupportedOperationException();
    }

    @Override
    public int update(Uri uri, ContentValues values, String selection, String[] args) {
        throw new UnsupportedOperationException();
    }
}
