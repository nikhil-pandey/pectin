# Sent on stdin to /bin/sh. Only the numeric iostat options come from the controller.
export LC_ALL=C
/usr/sbin/sysctl hw.model hw.memsize kern.osproductversion || exit 1
/usr/sbin/ioreg -p IODeviceTree -n product -r -d 1 -l -w0 | /usr/bin/grep '"product-name"'

# Each line after the initial uptime average covers one interval. iostat
# repeats the column headings, so accept only rows with a numeric idle column.
/usr/sbin/iostat -dC -n 0 "$@" |
while read -r user system idle; do
    case "$idle" in
        ''|*[!0-9]*) continue ;;
    esac
    printf 'idle %s\n' "$idle" || exit 1
    /usr/sbin/ioreg -r -c IOPlatformExpert -d 1 -l -w0 |
        /usr/bin/grep -E -e '"Pi5CPU(MeasuredFrequencyHz|TimeInStateSeconds)"' \
            -e '"Pi5Fan(Route|DutyPercent|Tach|TachValid)"' \
            -e '"Pi5SoCTemperature(MilliC|Valid)"' \
            -e '"Pi5(CoreRailValid|PowerRails)"'
    /usr/sbin/ioreg -r -c PectinV3DAccelerator -d 1 -l -w0 | /usr/bin/grep '"PerformanceStatistics"'
    /usr/sbin/sysctl vm.swapusage
    # Accounting names exclude arguments and session titles.
    /bin/ps -Ar -o pid=,pcpu=,ucomm= | /usr/bin/head -5
    printf 'end\n' || exit 1
done
