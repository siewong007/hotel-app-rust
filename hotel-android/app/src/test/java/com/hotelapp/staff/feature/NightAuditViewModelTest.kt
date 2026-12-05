package com.hotelapp.staff.feature

import com.hotelapp.staff.core.auth.StaffSession
import com.hotelapp.staff.data.dto.UserSummaryDto
import com.hotelapp.staff.feature.nightaudit.NightAuditViewModel
import com.hotelapp.staff.testutil.FakeOperationsRepository
import com.hotelapp.staff.testutil.MainDispatcherRule
import com.hotelapp.staff.testutil.TestFixtures
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class NightAuditViewModelTest {

    @get:Rule
    val mainDispatcherRule = MainDispatcherRule()

    @Test
    fun `loads preview and history on init`() = runTest {
        val repo = FakeOperationsRepository()
        val vm = NightAuditViewModel(TestFixtures.adminSession(), repo)
        advanceUntilIdle()

        assertEquals(true, vm.uiState.value.preview?.canRun)
        assertEquals(1, vm.uiState.value.history.size)
        assertEquals(1, repo.previewDates.size)
        assertEquals(1, repo.listCalls)
    }

    @Test
    fun `runNightAudit enforces night_audit execute permission and refreshes on success`() = runTest {
        val repo = FakeOperationsRepository()
        val readOnly = StaffSession(
            user = UserSummaryDto(id = 3L, username = "auditor"),
            roles = listOf("auditor"),
            permissions = listOf("night_audit:read"),
        )
        val deniedVm = NightAuditViewModel(readOnly, repo)
        advanceUntilIdle()

        deniedVm.runNightAudit(notes = "Should fail")
        advanceUntilIdle()
        assertTrue(repo.runRequests.isEmpty())
        assertTrue(deniedVm.uiState.value.actionError?.contains("permission", ignoreCase = true) == true)

        val adminVm = NightAuditViewModel(TestFixtures.adminSession(), repo)
        advanceUntilIdle()
        var ranOk = false
        adminVm.runNightAudit(notes = "End of day close") { ranOk = true }
        advanceUntilIdle()

        assertTrue(ranOk)
        assertEquals(1, repo.runRequests.size)
        assertEquals("End of day close", repo.runRequests.single().notes)
        assertEquals("Night audit completed.", adminVm.uiState.value.actionNotice)
        assertTrue(repo.listCalls >= 3)
    }
}
