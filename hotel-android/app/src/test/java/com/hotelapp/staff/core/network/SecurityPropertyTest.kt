package com.hotelapp.staff.core.network

import com.hotelapp.staff.core.auth.StaffCredentialHelper
import com.hotelapp.staff.core.config.ServerUrlNormalizer
import okhttp3.Cookie
import okhttp3.HttpUrl.Companion.toHttpUrl
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.random.Random

private class PropertyCookieStorage : CookieStorage {
    var payload: ByteArray? = null
    override fun read(): ByteArray? = payload
    override fun write(data: ByteArray) { payload = data }
    override fun clear() { payload = null }
}

private class PropertyXorCipher : SecretCipher {
    override fun encrypt(plain: ByteArray): ByteArray = plain.map { (it.toInt() xor 0x5A).toByte() }.toByteArray()
    override fun decrypt(cipherText: ByteArray): ByteArray = cipherText.map { (it.toInt() xor 0x5A).toByte() }.toByteArray()
}

class SecurityPropertyTest {

    @Test
    fun `ServerUrlNormalizer rejects unsafe hosts in release mode and is idempotent on public https hosts`() {
        val rng = Random(202612061L)
        repeat(100) { idx ->
            val sub = "hotel${rng.nextInt(1, 999)}-${idx}"
            val publicUrl = "HTTPS://$sub.Example.COM:443///api/"
            val normalized = ServerUrlNormalizer.normalize(publicUrl, allowCleartext = false).getOrThrow()
            assertEquals("https://$sub.example.com", normalized)
            assertEquals(normalized, ServerUrlNormalizer.normalize(normalized, allowCleartext = false).getOrThrow())

            val unsafeInputs = listOf(
                "http://$sub.example.com",
                "https://localhost:${8000 + idx}",
                "https://$sub.localhost",
                "https://$sub.local",
                "https://127.0.${rng.nextInt(0, 255)}.${rng.nextInt(1, 254)}",
                "https://10.0.${rng.nextInt(0, 255)}.${rng.nextInt(1, 254)}",
                "https://192.168.${rng.nextInt(0, 255)}.${rng.nextInt(1, 254)}",
                "https://[::1]:${8000 + idx}",
            )
            unsafeInputs.forEach { bad ->
                assertTrue("Expected rejection for $bad", ServerUrlNormalizer.normalize(bad, allowCleartext = false).isFailure)
            }
        }
    }

    @Test
    fun `StaffCredentialHelper round-trips normalized origin and isolates foreign origins`() {
        val rng = Random(202612062L)
        val delimiters = listOf(":", "/", "@", ".", "_", "|")
        repeat(100) { idx ->
            val d = delimiters[rng.nextInt(delimiters.size)]
            val username = "staff${d}${rng.nextInt(10, 999)}_${idx}"
            val originA = "https://hotel-a-${idx}.example.com"
            val originB = "https://hotel-b-${idx}.example.com"
            val scoped = StaffCredentialHelper.scopedCredentialId(originA, username)

            val ok = StaffCredentialHelper.extractUsernameForOrigin(scoped, "$originA:443/api")
            assertTrue(ok.isSuccess)
            assertEquals(username, ok.getOrNull())

            val cross = StaffCredentialHelper.extractUsernameForOrigin(scoped, originB)
            assertTrue(cross.isFailure)
        }
    }

    @Test
    fun `StaffCredentialHelper preserves pipe characters inside usernames`() {
        val origin = "https://hotel.example.com"
        val scoped = StaffCredentialHelper.scopedCredentialId(origin, "alice|desk")
        val extracted = StaffCredentialHelper.extractUsernameForOrigin(scoped, origin)
        assertTrue(extracted.isSuccess)
        assertEquals("alice|desk", extracted.getOrNull())
    }

    @Test
    fun `EncryptedCookieJar clearForHost isolates cookies across distinct hosts`() {
        val rng = Random(202612063L)
        repeat(100) { idx ->
            val jar = EncryptedCookieJar(PropertyCookieStorage(), PropertyXorCipher()) { 1_000_000L }
            val hostA = "alpha-${idx}.example.com"
            val hostB = "beta-${idx}-${rng.nextInt(1, 99)}.example.com"
            val urlA = "https://$hostA/api/auth/refresh".toHttpUrl()
            val urlB = "https://$hostB/api/auth/refresh".toHttpUrl()

            val cookieA = Cookie.Builder()
                .name("refresh_token")
                .value("rtA_$idx")
                .hostOnlyDomain(hostA)
                .path("/api/auth")
                .expiresAt(2_000_000L)
                .httpOnly()
                .secure()
                .build()
            val cookieB = Cookie.Builder()
                .name("refresh_token")
                .value("rtB_$idx")
                .hostOnlyDomain(hostB)
                .path("/api/auth")
                .expiresAt(2_000_000L)
                .httpOnly()
                .secure()
                .build()

            jar.saveFromResponse(urlA, listOf(cookieA))
            jar.saveFromResponse(urlB, listOf(cookieB))
            jar.clearForHost(hostA)

            assertTrue(jar.loadForRequest(urlA).isEmpty())
            val remainingB = jar.loadForRequest(urlB)
            assertFalse(remainingB.isEmpty())
            assertEquals("rtB_$idx", remainingB.first().value)
        }
    }
}
