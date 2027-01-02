# Pectin NVRAM controller

The [controller](src/controller.rs) replaces the controller in `drivers/nvram` at `47c71a1b`. The Pi has
no Apple VM host device. macOS needs a registered IONVRAMController before it publishes the IONVRAM
resource. The [startup path](../kernel-runtime/src/discovery.rs) supplies the target's generated
virtual method indices and calls registration between the RTC and storage drivers.

Registration copies the firmware bank from `/chosen` after validating its size. The service, class,
table, lock and bank live for the boot. Read and write hold the lock for the checked range. Sync takes
a locked snapshot and releases the lock before calling the [startup store](../../crates/kernel-keystore/src/ffi/store/transaction.rs).
The controller preserves the original error handling. It reports snapshot allocation failure but still
acknowledges sync if the journal reports a write failure. A successful return cannot confirm persistence.

The [bounds checks](src/bank.rs) preserve the original compile-time cases, including overflow.
The existing startup fixture records the registration event. It does not exercise an XNU controller
or writes to a real disk.
