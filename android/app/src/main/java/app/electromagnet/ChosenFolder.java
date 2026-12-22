package app.electromagnet;

import android.content.ContentResolver;
import android.content.Context;
import android.content.Intent;
import android.content.UriPermission;
import android.database.Cursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.DocumentsContract;
import android.provider.DocumentsContract.Document;
import android.system.OsConstants;
import android.webkit.MimeTypeMap;

import java.io.FileNotFoundException;
import java.util.Locale;

/**
 * A folder picked with the phone's own folder picker, on the phone or on a
 * memory card. Android gives the app access to that folder and nothing else.
 */
final class ChosenFolder {
    /** The phone's own storage and memory cards. Files there can be written in any order, which torrents need. */
    private static final String STORAGE = "com.android.externalstorage.documents";

    private ChosenFolder() {}

    /** Whether torrents can be saved in what was picked. */
    static boolean isUsable(Uri tree) {
        return tree != null && STORAGE.equals(tree.getAuthority()) && DocumentsContract.isTreeUri(tree);
    }

    /** Keeps the access after the app is closed. */
    static void keep(Context context, Uri tree) {
        context.getContentResolver().takePersistableUriPermission(tree, Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
    }

    /** "Movies/Torrents", or "Memory card/Torrents". */
    static String label(Context context, Uri tree) {
        String[] parts = DocumentsContract.getTreeDocumentId(tree).split(":", 2);
        String path = parts.length > 1 ? parts[1] : "";
        if ("primary".equals(parts[0])) return path;
        String card = context.getString(R.string.memory_card);
        return path.isEmpty() ? card : card + "/" + path;
    }

    /** Opens a file for reading and writing. Returns its handle, or an error number below zero. */
    static synchronized int open(Context context, String folder, String path, boolean create) {
        try {
            Uri tree = Uri.parse(folder);
            if (!isKept(context, tree) || type(context, document(tree, "")) == null) return -OsConstants.ENODEV;
            Uri file = document(tree, path);
            String type = type(context, file);
            if (type == null && !create) return -OsConstants.ENOENT;
            if (Document.MIME_TYPE_DIR.equals(type)) return -OsConstants.EISDIR;
            if (type == null) create(context, tree, path);
            ParcelFileDescriptor handle = context.getContentResolver().openFileDescriptor(file, "rw");
            return handle == null ? -OsConstants.EIO : handle.detachFd();
        } catch (FileNotFoundException | SecurityException e) {
            return -OsConstants.EACCES;
        } catch (RuntimeException e) {
            return -OsConstants.EIO;
        }
    }

    /** Deletes a file, or a folder if nothing is left inside. */
    static synchronized int delete(Context context, String folder, String path, boolean isFolder) {
        try {
            Uri tree = Uri.parse(folder);
            Uri file = document(tree, path);
            String type = path.isEmpty() ? null : type(context, file);
            if (type == null || isFolder != Document.MIME_TYPE_DIR.equals(type)) return 0;
            if (isFolder && !isEmpty(context, tree, file)) return 0;
            DocumentsContract.deleteDocument(context.getContentResolver(), file);
        } catch (FileNotFoundException | RuntimeException e) {
            return -OsConstants.EACCES;
        }
        return 0;
    }

    /** Read-only, for the app someone chose to open a file with. */
    static ParcelFileDescriptor read(Context context, String folder, String path) throws FileNotFoundException {
        Uri tree = Uri.parse(folder);
        if (!isKept(context, tree)) throw new FileNotFoundException();
        return context.getContentResolver().openFileDescriptor(document(tree, path), "r");
    }

    private static boolean isKept(Context context, Uri tree) {
        if (!isUsable(tree)) return false;
        for (UriPermission kept : context.getContentResolver().getPersistedUriPermissions()) {
            if (kept.isWritePermission() && kept.getUri().equals(tree)) return true;
        }
        return false;
    }

    /** Names in this storage are simply paths, so nothing has to be searched. */
    private static Uri document(Uri tree, String path) {
        for (String part : path.split("/")) {
            if (part.equals("..") || part.equals(".")) throw new IllegalArgumentException();
        }
        String root = DocumentsContract.getTreeDocumentId(tree);
        String id = path.isEmpty() ? root : root.endsWith(":") || root.endsWith("/") ? root + path : root + "/" + path;
        return DocumentsContract.buildDocumentUriUsingTree(tree, id);
    }

    /** What kind of thing is there, or null if there is nothing. */
    private static String type(Context context, Uri document) {
        try (Cursor c = context.getContentResolver().query(document, new String[]{Document.COLUMN_MIME_TYPE}, null, null, null)) {
            return c != null && c.moveToFirst() ? c.getString(0) : null;
        } catch (IllegalArgumentException e) {
            return null; // how the storage says that it isn't there
        }
    }

    private static boolean isEmpty(Context context, Uri tree, Uri folder) {
        Uri inside = DocumentsContract.buildChildDocumentsUriUsingTree(tree, DocumentsContract.getDocumentId(folder));
        try (Cursor c = context.getContentResolver().query(inside, new String[]{Document.COLUMN_DOCUMENT_ID}, null, null, null)) {
            return c != null && c.getCount() == 0;
        }
    }

    private static void create(Context context, Uri tree, String path) throws FileNotFoundException {
        ContentResolver resolver = context.getContentResolver();
        for (int end = path.indexOf('/'); end >= 0; end = path.indexOf('/', end + 1)) {
            if (type(context, document(tree, path.substring(0, end))) == null) make(resolver, tree, path.substring(0, end), Document.MIME_TYPE_DIR);
        }
        // A type that doesn't match the ending would make the phone add one.
        String type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(path.substring(path.lastIndexOf('.') + 1).toLowerCase(Locale.ROOT));
        make(resolver, tree, path, type == null ? "application/octet-stream" : type);
    }

    private static void make(ContentResolver resolver, Uri tree, String path, String type) throws FileNotFoundException {
        int slash = path.lastIndexOf('/');
        Uri made = DocumentsContract.createDocument(resolver, document(tree, slash < 0 ? "" : path.substring(0, slash)), type, path.substring(slash + 1));
        if (made == null) throw new FileNotFoundException();
        if (!DocumentsContract.getDocumentId(made).equals(DocumentsContract.getDocumentId(document(tree, path)))) {
            DocumentsContract.deleteDocument(resolver, made); // saved under another name, so it would not be found again
            throw new FileNotFoundException();
        }
    }
}
