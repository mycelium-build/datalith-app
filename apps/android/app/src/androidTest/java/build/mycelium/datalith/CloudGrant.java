package build.mycelium.datalith;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.provider.DocumentsContract;

public final class CloudGrant extends BroadcastReceiver {
    @Override public void onReceive(Context context, Intent intent) {
        context.grantUriPermission("build.mycelium.datalith.mobile",
            DocumentsContract.buildTreeDocumentUri(CloudDocuments.AUTHORITY, "root"),
            Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION |
            Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION | Intent.FLAG_GRANT_PREFIX_URI_PERMISSION);
        setResultCode(1);
    }
}
