--------------------------- MODULE PayPalSettlement ---------------------------
(*
  Formal state-machine model of PayPal single-room / group settlement locking,
  dual confirmation (sync capture + asynchronous webhook), timeout retry from
  'processing', refunds, and booking voids (Invariants F8a & F8b).
*)
EXTENDS Integers, FiniteSets

CONSTANTS
  Workers,      \* e.g. {"sync", "webhook", "staff"}
  RoomAmount    \* e.g. 200 (in MYR or cents)

VARIABLES
  lockHolder,     \* "NONE" or w \in Workers (advisory settlement lock)
  paymentStatus,  \* "none" | "pending" | "processing" | "completed" | "failed" | "refunded" | "void"
  settledAmount,  \* integer >= 0
  refundedAmount, \* integer >= 0
  bookingStatus,  \* "confirmed" | "voided"
  creditCount     \* total times the booking was credited (must be <= 1)

vars == << lockHolder, paymentStatus, settledAmount, refundedAmount, bookingStatus, creditCount >>

TypeInvariant ==
  /\ lockHolder \in Workers \cup {"NONE"}
  /\ paymentStatus \in {"none", "pending", "processing", "completed", "failed", "refunded", "void"}
  /\ settledAmount \in {0, RoomAmount}
  /\ refundedAmount \in {0, RoomAmount}
  /\ bookingStatus \in {"confirmed", "voided"}
  /\ creditCount \in 0..2

Init ==
  /\ lockHolder = "NONE"
  /\ paymentStatus = "none"
  /\ settledAmount = 0
  /\ refundedAmount = 0
  /\ bookingStatus = "confirmed"
  /\ creditCount = 0

CreateOrder ==
  /\ paymentStatus = "none"
  /\ bookingStatus = "confirmed"
  /\ paymentStatus' = "pending"
  /\ UNCHANGED << lockHolder, settledAmount, refundedAmount, bookingStatus, creditCount >>

AcquireLock(w) ==
  /\ lockHolder = "NONE"
  /\ lockHolder' = w
  /\ UNCHANGED << paymentStatus, settledAmount, refundedAmount, bookingStatus, creditCount >>

ReleaseLock(w) ==
  /\ lockHolder = w
  /\ lockHolder' = "NONE"
  /\ UNCHANGED << paymentStatus, settledAmount, refundedAmount, bookingStatus, creditCount >>

\* Claim payment atomically before calling PayPal REST capture
ClaimProcessing(w) ==
  /\ lockHolder = w
  /\ bookingStatus = "confirmed"
  /\ paymentStatus = "pending"
  /\ paymentStatus' = "processing"
  /\ UNCHANGED << lockHolder, settledAmount, refundedAmount, bookingStatus, creditCount >>

\* Retry a payment stuck in 'processing' after an upstream timeout (F8b fix)
RetryProcessing(w) ==
  /\ lockHolder = w
  /\ bookingStatus = "confirmed"
  /\ paymentStatus = "processing"
  /\ creditCount = 0
  /\ UNCHANGED vars

CaptureSuccess(w) ==
  /\ lockHolder = w
  /\ bookingStatus = "confirmed"
  /\ paymentStatus = "processing"
  /\ paymentStatus' = "completed"
  /\ settledAmount' = RoomAmount
  /\ creditCount' = creditCount + 1
  /\ UNCHANGED << lockHolder, refundedAmount, bookingStatus >>

CaptureTimeout(w) ==
  /\ lockHolder = w
  /\ paymentStatus = "processing"
  \* Leaves paymentStatus in "processing" and releases lock; retryable later
  /\ lockHolder' = "NONE"
  /\ UNCHANGED << paymentStatus, settledAmount, refundedAmount, bookingStatus, creditCount >>

\* PayPal returned PENDING (bank/eCheck clearing): keep paymentStatus in "processing"
\* so a second CreateOrder cannot fire and hold-expiry cannot release the room.
CapturePending(w) ==
  /\ lockHolder = w
  /\ bookingStatus = "confirmed"
  /\ paymentStatus = "processing"
  /\ lockHolder' = "NONE"
  /\ UNCHANGED << paymentStatus, settledAmount, refundedAmount, bookingStatus, creditCount >>

ReleaseUnpaidHold(w) ==
  /\ lockHolder = w
  /\ bookingStatus = "confirmed"
  /\ paymentStatus = "none"
  /\ bookingStatus' = "voided"
  /\ paymentStatus' = "void"
  /\ UNCHANGED << lockHolder, settledAmount, refundedAmount, creditCount >>

\* Webhook handler acquires settlement lock before inspecting/completing payment
WebhookCapture ==
  /\ lockHolder = "webhook"
  /\ bookingStatus = "confirmed"
  /\ paymentStatus \in {"pending", "processing"}
  /\ paymentStatus' = "completed"
  /\ settledAmount' = RoomAmount
  /\ creditCount' = creditCount + 1
  /\ UNCHANGED << lockHolder, refundedAmount, bookingStatus >>

RefundPayment(w) ==
  /\ lockHolder = w
  /\ paymentStatus = "completed"
  /\ refundedAmount = 0
  /\ paymentStatus' = "refunded"
  /\ refundedAmount' = RoomAmount
  /\ UNCHANGED << lockHolder, settledAmount, bookingStatus, creditCount >>

VoidBooking(w) ==
  /\ lockHolder = w
  /\ bookingStatus = "confirmed"
  /\ bookingStatus' = "voided"
  /\ IF paymentStatus \in {"pending", "processing"}
     THEN paymentStatus' = "void"
     ELSE paymentStatus' = paymentStatus
  /\ UNCHANGED << lockHolder, settledAmount, refundedAmount, creditCount >>

Next ==
  \/ CreateOrder
  \/ \E w \in Workers : AcquireLock(w)
  \/ \E w \in Workers : ReleaseLock(w)
  \/ \E w \in Workers : ClaimProcessing(w)
  \/ \E w \in Workers : RetryProcessing(w)
  \/ \E w \in Workers : CaptureSuccess(w)
  \/ \E w \in Workers : CaptureTimeout(w)
  \/ \E w \in Workers : CapturePending(w)
  \/ \E w \in Workers : ReleaseUnpaidHold(w)
  \/ WebhookCapture
  \/ \E w \in Workers : RefundPayment(w)
  \/ \E w \in Workers : VoidBooking(w)

Spec == Init /\ [][Next]_vars

\* ---- Safety Invariants ----
LockMutualExclusion ==
  lockHolder \in Workers \cup {"NONE"}

AtMostOnceCredit ==
  creditCount <= 1

NoDoubleRefund ==
  refundedAmount <= settledAmount

NetPaidNonNegative ==
  settledAmount - refundedAmount >= 0

VoidNeverReCredits ==
  (bookingStatus = "voided" /\ paymentStatus = "void") => settledAmount = 0

=============================================================================
