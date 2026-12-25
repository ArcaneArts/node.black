package black.node.phone

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import app.tauri.annotation.InvokeArg
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

@InvokeArg class KeepSecretArgs {
  lateinit var name: String
  var value: String? = null
}
@InvokeArg class SecretArgs { lateinit var name: String }

/**
 * Secrets, encrypted with a key that never leaves the keystore of the phone. A copy of our files on
 * another phone is worth nothing.
 */
internal object Secrets {
  private const val STORE = "AndroidKeyStore"
  private const val OURS = "black.node.secrets"
  private const val HOW = "AES/GCM/NoPadding"

  private fun kept(context: Context) = context.getSharedPreferences("secrets", Context.MODE_PRIVATE)

  private fun key(): SecretKey {
    val store = KeyStore.getInstance(STORE).apply { load(null) }
    (store.getKey(OURS, null) as? SecretKey)?.let { return it }
    val new = KeyGenParameterSpec.Builder(OURS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
      .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).setKeySize(256).build()
    return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, STORE).apply { init(new) }.generateKey()
  }

  @Synchronized fun keep(context: Context, name: String, value: String?) {
    val change = kept(context).edit()
    if (value == null) change.remove(name) else {
      val cipher = Cipher.getInstance(HOW).apply { init(Cipher.ENCRYPT_MODE, key()) }
      // The name is part of it, so one secret cannot be passed off as another.
      cipher.updateAAD(name.toByteArray())
      val text = cipher.iv + cipher.doFinal(value.toByteArray())
      change.putString(name, Base64.encodeToString(text, Base64.NO_WRAP))
    }
    check(change.commit()) { "the phone could not keep this" }
  }

  @Synchronized fun get(context: Context, name: String): String? {
    val text = Base64.decode(kept(context).getString(name, null) ?: return null, Base64.NO_WRAP)
    val cipher = Cipher.getInstance(HOW).apply { init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, text, 0, 12)) }
    cipher.updateAAD(name.toByteArray())
    return String(cipher.doFinal(text, 12, text.size - 12))
  }
}
