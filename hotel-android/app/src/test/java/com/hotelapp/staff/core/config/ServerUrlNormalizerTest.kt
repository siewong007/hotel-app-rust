package com.hotelapp.staff.core.config

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ServerUrlNormalizerTest {

    @Test
    fun `trims whitespace and trailing slashes`() {
        val res = ServerUrlNormalizer.normalize("  http://10.0.2.2:3030///  ", allowCleartext = true)
        assertEquals("http://10.0.2.2:3030", res.getOrThrow())
    }

    @Test
    fun `adds scheme when omitted and strips default ports`() {
        val res = ServerUrlNormalizer.normalize("saliminn.my:443/", allowCleartext = false)
        assertEquals("https://saliminn.my", res.getOrThrow())
    }

    @Test
    fun `rejects cleartext http when allowCleartext is false`() {
        val res = ServerUrlNormalizer.normalize("http://10.0.2.2:3030", allowCleartext = false)
        assertTrue(res.isFailure)
    }

    @Test
    fun `rejects blank input`() {
        assertTrue(ServerUrlNormalizer.normalize("   ", allowCleartext = true).isFailure)
    }

    @Test
    fun `preserves brackets on IPv6 literal URLs`() {
        val res = ServerUrlNormalizer.normalize("http://[::1]:3030/", allowCleartext = true)
        assertEquals("http://[::1]:3030", res.getOrThrow())
    }

    @Test
    fun `strips accidental trailing api and health suffixes`() {
        assertEquals(
            "https://saliminn.my",
            ServerUrlNormalizer.normalize("https://saliminn.my/api/", allowCleartext = false).getOrThrow(),
        )
        assertEquals(
            "http://10.0.2.2:3030",
            ServerUrlNormalizer.normalize("http://10.0.2.2:3030/health", allowCleartext = true).getOrThrow(),
        )
    }

    @Test
    fun `rejects private IP literals and localhost in release mode`() {
        for (unsafe in listOf(
            "https://127.0.0.1",
            "https://10.0.2.2:3030",
            "https://192.168.1.10",
            "https://172.16.0.5",
            "https://169.254.169.254",
            "https://localhost",
            "https://[::1]",
        )) {
            assertTrue("expected rejection for $unsafe", ServerUrlNormalizer.normalize(unsafe, allowCleartext = false).isFailure)
        }
    }
}
