# A battery script for NimbleBar: prints this PC's own battery, if it has
# one, as "Name: percent", adding "charging" while it's plugged in.
#
# In nimblebar.ini:
#   [battery_scripts]
#   laptop = powershell -NoProfile -ExecutionPolicy Bypass -File "C:\path\to\laptop.ps1"
#
# A script has 10 seconds; print one line per device, nothing else needed.
$b = Get-CimInstance -ClassName Win32_Battery -ErrorAction SilentlyContinue | Select-Object -First 1
if ($b) {
    # BatteryStatus 2 = on AC power; 6 to 9 = charging.
    $charging = if ($b.BatteryStatus -in 2, 6, 7, 8, 9) { " charging" } else { "" }
    Write-Output ("Laptop: {0}{1}" -f $b.EstimatedChargeRemaining, $charging)
}
