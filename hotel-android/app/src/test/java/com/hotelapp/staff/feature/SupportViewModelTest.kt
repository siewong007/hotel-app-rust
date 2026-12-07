package com.hotelapp.staff.feature

import com.hotelapp.staff.core.auth.StaffSession
import com.hotelapp.staff.data.dto.UserSummaryDto
import com.hotelapp.staff.feature.support.SupportViewModel
import com.hotelapp.staff.testutil.FakeSupportRepository
import com.hotelapp.staff.testutil.MainDispatcherRule
import com.hotelapp.staff.testutil.TestFixtures
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class SupportViewModelTest {

    @get:Rule
    val mainDispatcherRule = MainDispatcherRule()

    @Test
    fun `loads inbox items and passes filter queries`() = runTest {
        val repo = FakeSupportRepository()
        val vm = SupportViewModel(TestFixtures.adminSession(), repo)
        advanceUntilIdle()

        assertEquals(1, vm.uiState.value.items.size)
        assertEquals(1L, vm.uiState.value.metrics.waitingForStaff)

        vm.setQueueFilter("unassigned")
        advanceUntilIdle()
        vm.setStatusFilter("resolved")
        advanceUntilIdle()

        assertEquals(Triple("unassigned", "resolved", null), repo.listQueries.last())

        // Default initial query sends status = null ("all") and backend queue/status enums work.
        assertEquals(Triple<String?, String?, String?>(null, null, null), repo.listQueries.first())
        vm.setQueueFilter("at_risk")
        advanceUntilIdle()
        vm.setStatusFilter("waiting_for_guest")
        advanceUntilIdle()
        assertEquals(Triple("at_risk", "waiting_for_guest", null), repo.listQueries.last())
    }

    @Test
    fun `sendMessage passes expectedVersion and increments conversation version`() = runTest {
        val repo = FakeSupportRepository()
        val vm = SupportViewModel(TestFixtures.adminSession(), repo)
        advanceUntilIdle()

        vm.openConversation(42L)
        advanceUntilIdle()
        assertEquals(3L, vm.uiState.value.selectedDetail?.conversation?.version)

        var sentOk = false
        vm.sendMessage("Towels are on the way!") { sentOk = true }
        advanceUntilIdle()

        assertTrue(sentOk)
        assertEquals(3L, repo.sentMessages.single().second.expectedVersion)
        assertEquals(4L, vm.uiState.value.selectedDetail?.conversation?.version)
        assertEquals("Reply sent.", vm.uiState.value.actionNotice)
    }

    @Test
    fun `http 409 conflict reloads latest detail and sets conflictBanner`() = runTest {
        val repo = FakeSupportRepository()
        val vm = SupportViewModel(TestFixtures.adminSession(), repo)
        advanceUntilIdle()

        vm.openConversation(42L)
        advanceUntilIdle()
        val updatedRemotely = repo.sampleConversation.copy(version = 9L, assignedToName = "Farah")
        repo.detailResult = Result.success(repo.detailResult.getOrThrow().copy(conversation = updatedRemotely))
        repo.failNextMessageWith409()

        vm.sendMessage("Conflicting reply")
        advanceUntilIdle()

        assertEquals(SupportViewModel.CONFLICT_MESSAGE, vm.uiState.value.conflictBanner)
        assertEquals(9L, vm.uiState.value.selectedDetail?.conversation?.version)
        assertNull(vm.uiState.value.detailError)
        assertEquals(listOf(42L, 42L), repo.detailCalls)
    }

    @Test
    fun `applyAction enforces permissions and forwards expectedVersion`() = runTest {
        val repo = FakeSupportRepository()
        val readOnlySession = StaffSession(
            user = UserSummaryDto(id = 2L, username = "viewer"),
            roles = listOf("viewer"),
            permissions = listOf("support:read"),
        )
        val deniedVm = SupportViewModel(readOnlySession, repo, initialConversationId = 42L)
        advanceUntilIdle()

        deniedVm.applyAction("claim")
        advanceUntilIdle()
        assertTrue(repo.appliedActions.isEmpty())
        assertTrue(deniedVm.uiState.value.detailError?.contains("support:assign") == true)

        val adminVm = SupportViewModel(TestFixtures.adminSession(), repo, initialConversationId = 42L)
        advanceUntilIdle()
        adminVm.applyAction("claim")
        advanceUntilIdle()

        assertEquals(1, repo.appliedActions.size)
        assertEquals("claim", repo.appliedActions.single().second.action)
        assertEquals(3L, repo.appliedActions.single().second.expectedVersion)
    }
}
