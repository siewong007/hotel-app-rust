------------------------- MODULE InventorySerialization -------------------------
(*
  Formal concurrency model of online single/group room-type allocation with
  strict ascending advisory lock acquisition (`room_type_lock_order`) and
  physical GiST room exclusion (`bookings_no_room_date_overlap`) (Invariant R6).
*)
EXTENDS Integers, Sequences, FiniteSets

CONSTANTS
  RoomTypes,     \* e.g. {1, 2}
  RoomsPerType,  \* e.g. 2 physical rooms per type
  WalkInHold     \* e.g. 1 room reserved for walk-ins (online sellable <= RoomsPerType - WalkInHold)

ASSUME RoomsPerType >= 1 /\ WalkInHold >= 0 /\ WalkInHold <= RoomsPerType

VARIABLES
  heldLocks,      \* function Actor -> subset of RoomTypes currently locked
  maxLockHeld,    \* monotonic high-water mark per actor proving ascending lock acquisition
  onlineBooked,   \* function RoomType -> integer count of active online bookings
  roomBooked      \* function (RoomType \X 1..RoomsPerType) -> BOOLEAN (physical occupancy/booking)

Actors == {"online1", "online2"}

vars == << heldLocks, maxLockHeld, onlineBooked, roomBooked >>

TypeInvariant ==
  /\ \A a \in Actors : heldLocks[a] \subseteq RoomTypes
  /\ \A a \in Actors : maxLockHeld[a] \in {0} \cup RoomTypes
  /\ \A t \in RoomTypes : onlineBooked[t] \in 0..RoomsPerType
  /\ \A t \in RoomTypes, r \in 1..RoomsPerType : roomBooked[t, r] \in BOOLEAN

Init ==
  /\ heldLocks = [a \in Actors |-> {}]
  /\ maxLockHeld = [a \in Actors |-> 0]
  /\ onlineBooked = [t \in RoomTypes |-> 0]
  /\ roomBooked = [t \in RoomTypes, r \in 1..RoomsPerType |-> FALSE]

FreePhysicalRooms(t) ==
  Cardinality({ r \in 1..RoomsPerType : ~roomBooked[t, r] })

\* Online booking acquires room-type advisory locks strictly in ascending ID order.
AcquireTypeLock(a, t) ==
  /\ t \notin heldLocks[a]
  /\ \A other \in Actors : t \notin heldLocks[other]
  /\ t > maxLockHeld[a]
  /\ heldLocks' = [heldLocks EXCEPT ![a] = @ \cup {t}]
  /\ maxLockHeld' = [maxLockHeld EXCEPT ![a] = t]
  /\ UNCHANGED << onlineBooked, roomBooked >>

\* Commit an online allocation + assign a free physical room while holding lock(t)
CommitOnlineBooking(a, t, r) ==
  /\ t \in heldLocks[a]
  /\ ~roomBooked[t, r]
  /\ FreePhysicalRooms(t) > WalkInHold
  /\ onlineBooked' = [onlineBooked EXCEPT ![t] = @ + 1]
  /\ roomBooked' = [roomBooked EXCEPT ![t, r] = TRUE]
  /\ UNCHANGED << heldLocks, maxLockHeld >>

ReleaseAllLocks(a) ==
  /\ heldLocks[a] # {}
  /\ heldLocks' = [heldLocks EXCEPT ![a] = {}]
  /\ maxLockHeld' = [maxLockHeld EXCEPT ![a] = 0]
  /\ UNCHANGED << onlineBooked, roomBooked >>

Next ==
  \/ \E a \in Actors, t \in RoomTypes : AcquireTypeLock(a, t)
  \/ \E a \in Actors, t \in RoomTypes, r \in 1..RoomsPerType : CommitOnlineBooking(a, t, r)
  \/ \E a \in Actors : ReleaseAllLocks(a)

Spec == Init /\ [][Next]_vars

\* ---- Safety Invariants ----
LockExclusion ==
  \A a1, a2 \in Actors : a1 # a2 => (heldLocks[a1] \cap heldLocks[a2] = {})

LockOrderStrictlyAscending ==
  \A a \in Actors, t \in heldLocks[a] : t <= maxLockHeld[a]

OnlineRespectsWalkInHold ==
  \A t \in RoomTypes : onlineBooked[t] <= RoomsPerType - WalkInHold

NoDoublePhysicalRoom ==
  \A t \in RoomTypes :
    Cardinality({ r \in 1..RoomsPerType : roomBooked[t, r] }) = onlineBooked[t]

=============================================================================
