//! 26B131 IOHIDEventService bindings from kernel/interfaces/gen_pwrbtn_kpi.py at 17b1f41.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::Write;
use std::path::Path;

const SYMBOLS: [(&str, &str); 11] = [
    (
        "kpi_pwrbtn_vtable_IOHIDEventService",
        "__ZTV17IOHIDEventService",
    ),
    (
        "kpi_pwrbtn_gMetaClass_IOHIDEventService",
        "__ZN17IOHIDEventService10gMetaClassE",
    ),
    (
        "kpi_pwrbtn_IOHIDEventService_ctor",
        "__ZN17IOHIDEventServiceC2EPK11OSMetaClass",
    ),
    (
        "kpi_pwrbtn_IOHIDEventService_init",
        "__ZN17IOHIDEventService4initEP12OSDictionary",
    ),
    (
        "kpi_pwrbtn_IOHIDEventService_start",
        "__ZN17IOHIDEventService5startEP9IOService",
    ),
    (
        "kpi_pwrbtn_IOHIDEventService_handleStart",
        "__ZN17IOHIDEventService11handleStartEP9IOService",
    ),
    (
        "kpi_pwrbtn_IOHIDEventService_dispatchEvent",
        "__ZN17IOHIDEventService13dispatchEventEP10IOHIDEventj",
    ),
    (
        "kpi_pwrbtn_IOHIDEvent_keyboardEvent",
        "__ZN10IOHIDEvent13keyboardEventEyjjbj",
    ),
    (
        "kpi_pwrbtn_IOHIDEvent_temperatureEvent",
        "__ZN10IOHIDEvent16temperatureEventEyij",
    ),
    (
        "kpi_pwrbtn_IOHIDEvent_getIntegerValue",
        "__ZN10IOHIDEvent15getIntegerValueEjj",
    ),
    (
        "kpi_pwrbtn_IOWorkLoop_workLoop",
        "__ZN10IOWorkLoop8workLoopEv",
    ),
];

const BUTTONS: &str = "__ZTV27AppleVirtualPlatformButtons";
const TABLE_SIZE: &str = "kVtableSlotsIOHIDEventService";

// Output name, base implementation, platform override and compile-only slot.
const OVERRIDES: [(&str, &str, &str, usize); 5] = [
    (
        "kSlotPwrHandleStart",
        "__ZN17IOHIDEventService11handleStartEP9IOService",
        "__ZN27AppleVirtualPlatformButtons11handleStartEP9IOService",
        272,
    ),
    (
        "kSlotPwrGetPrimaryUsagePage",
        "__ZN17IOHIDEventService19getPrimaryUsagePageEv",
        "__ZN27AppleVirtualPlatformButtons19getPrimaryUsagePageEv",
        303,
    ),
    (
        "kSlotPwrGetPrimaryUsage",
        "__ZN17IOHIDEventService15getPrimaryUsageEv",
        "__ZN27AppleVirtualPlatformButtons15getPrimaryUsageEv",
        304,
    ),
    (
        "kSlotPwrCopyEvent",
        "__ZN17IOHIDEventService9copyEventEjP10IOHIDEventj",
        "__ZN27AppleVirtualPlatformButtons9copyEventEjP10IOHIDEventj",
        305,
    ),
    (
        "kSlotPwrGetWorkLoop",
        "__ZNK9IOService11getWorkLoopEv",
        "__ZNK27AppleVirtualPlatformButtons11getWorkLoopEv",
        215,
    ),
];

const STANDARD: [(usize, &str); 3] = [
    (0, "__ZN17IOHIDEventServiceD1Ev"),
    (1, "__ZN17IOHIDEventServiceD0Ev"),
    (7, "__ZNK17IOHIDEventService12getMetaClassEv"),
];

fn required() -> impl Iterator<Item = &'static str> {
    // Retain repeats and lookup order in the missing-symbol diagnostic.
    SYMBOLS
        .iter()
        .map(|&(_, name)| name)
        .chain(
            OVERRIDES
                .iter()
                .flat_map(|&(_, base, stock, _)| [base, stock]),
        )
        .chain([BUTTONS])
}

/// Ask the existing symbol and Mach-O readers for required symbols, optional
/// symbols and the two vtables. Only the selected words cross the process boundary.
pub fn inputs() -> String {
    let names = required().collect::<Vec<_>>().join(" ");
    let optional = STANDARD.map(|(_, name)| name).join(" ");
    format!("{names}\n{optional}\n{} {BUTTONS}\n", SYMBOLS[0].1)
}

// The parent writes the linker definitions and joins the slot rows to the IOKit profile.
fn artifacts(
    addresses: impl Iterator<Item = u64>,
    slots: &[(&str, usize)],
    report: bool,
) -> String {
    let mut output = String::new();
    if report {
        let values = slots
            .iter()
            .map(|(name, index)| format!("{name}={index}"))
            .collect::<Vec<_>>()
            .join(", ");
        write!(
            output,
            "[pectin:kext] pwrbtn: IOHIDEventService vtable {values} (cross-checked against AppleVirtualPlatformButtons)"
        ).unwrap();
    }
    output.push('\0');
    for ((name, _), address) in SYMBOLS.iter().zip(addresses) {
        writeln!(output, "{name} = {address:#x};").unwrap();
    }
    // Both Rust services use the same release-checked HID fields.
    output.push('\0');
    for (name, slot) in slots {
        writeln!(output, "{name} {slot}").unwrap();
    }
    output
}

/// Compile-only placeholders. The driver build forbids synthetic input for deployment.
pub fn synthetic() -> String {
    let addresses = (0..SYMBOLS.len()).map(|i| 0xffff_fe00_0740_0000 + i as u64 * 0x100);
    let mut slots = vec![(TABLE_SIZE, 326)];
    slots.extend(OVERRIDES.map(|(name, _, _, slot)| (name, slot)));
    artifacts(addresses, &slots, false)
}

fn read_table(line: &str) -> Result<Vec<u64>, std::num::ParseIntError> {
    line.split_ascii_whitespace().map(str::parse).collect()
}

fn matches(table: &[u64], address: u64) -> Vec<usize> {
    table
        .iter()
        .enumerate()
        .filter_map(|(i, &value)| (value == address).then_some(i))
        .collect()
}

pub fn generate(input: &str, image: &Path) -> Result<String, Box<dyn Error>> {
    let mut lines = input.lines();
    let mut symbols = BTreeMap::new();
    let mut missing = Vec::new();
    let mut values = lines
        .next()
        .ok_or("Missing symbol values")?
        .split_ascii_whitespace();
    for name in required() {
        let value = values.next().ok_or("Incomplete symbol list")?;
        if value == "-" {
            missing.push(format!("'{name}'"));
        } else {
            symbols.insert(name, value.parse::<u64>()?);
        }
    }
    if !missing.is_empty() {
        return Err(format!(
            "ERROR: pwrbtn: symbols missing from {}: [{}]",
            image.display(),
            missing.join(", ")
        )
        .into());
    }
    let optional = lines.next().ok_or("Missing OSObject symbols")?;
    let base = read_table(lines.next().ok_or("Missing IOHIDEventService vtable")?)?;
    let stock = read_table(
        lines
            .next()
            .ok_or("Missing AppleVirtualPlatformButtons vtable")?,
    )?;
    if base.len() != stock.len() {
        return Err(format!(
            "ERROR: pwrbtn: IOHIDEventService has {} slots, AppleVirtualPlatformButtons {}",
            base.len(),
            stock.len()
        )
        .into());
    }
    let mut slots = vec![(TABLE_SIZE, base.len())];
    for (label, base_name, stock_name, _) in OVERRIDES {
        let ib = matches(&base, symbols[base_name]);
        let ia = matches(&stock, symbols[stock_name]);
        // Base methods can occupy multiple slots. The unique platform override
        // must select one of those slots.
        if ia.len() != 1 || !ib.contains(&ia[0]) {
            return Err(format!(
                "ERROR: pwrbtn vtable: {stock_name} at {ia:?}, base {base_name} at {ib:?}"
            )
            .into());
        }
        slots.push((label, ia[0]));
    }
    let mut optional = optional.split_ascii_whitespace();
    for (index, name) in STANDARD {
        let value = optional.next().ok_or("Incomplete OSObject symbol list")?;
        if value == "-" {
            continue;
        }
        let actual = base.get(index).ok_or("list index out of range")?;
        if *actual != value.parse::<u64>()? {
            return Err(format!("ERROR: pwrbtn vtable: slot {index} is not {name}").into());
        }
    }
    let addresses = SYMBOLS.iter().map(|&(_, name)| symbols[name]);
    Ok(artifacts(addresses, &slots, true))
}
