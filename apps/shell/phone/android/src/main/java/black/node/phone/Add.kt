package black.node.phone

import android.app.Activity
import android.content.Intent
import android.os.Bundle

/**
 * An entry of the icon's menu, such as "New event". Shows nothing, and passes its link on.
 *
 * Before Android opens such an entry it ends every screen that the app has, and what somebody was
 * writing there would be gone. This screen is on its own, so there is nothing to end.
 */
class Add : Activity() {
  override fun onCreate(state: Bundle?) {
    super.onCreate(state)
    startActivity(Intent(Intent.ACTION_VIEW, intent.data).setPackage(packageName).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    finish()
  }
}
