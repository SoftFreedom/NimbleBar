# "Send to phone" for NimbleBar, Android over adb.
#
# NimbleBar has already disconnected the device from the PC when this runs.
# It passes the device in two environment variables:
#   NIMBLEBAR_DEVICE_NAME  e.g. WH-1000XM4
#   NIMBLEBAR_DEVICE_MAC   e.g. AA:BB:CC:DD:EE:FF
#
# This script tells the phone, over adb, to connect it. Android has no adb
# command that connects a Bluetooth device without root, so the phone side
# is an automation app listening for this broadcast. With Tasker:
#   Profile: Event > System > Intent Received, Action: nimblebar.CONNECT_AUDIO
#   Task:    Net > Bluetooth Connection, Device: %mac  (the extras arrive as
#            %mac and %name; MacroDroid and AutoBluetooth work the same way)
#
# In nimblebar.ini, under [general]:
#   send_to_phone = powershell -NoProfile -ExecutionPolicy Bypass -File phone\send-to-phone.ps1
#
# adb comes with Android's platform tools. Over USB it just works once USB
# debugging is on; over Wi-Fi, pair once with "adb pair" (Wireless debugging
# in Developer options), then "adb connect <phone-ip>:<port>". Put adb on
# PATH, or its full path below. With several phones, add -s <serial>.
$adb = "adb"
$name = $env:NIMBLEBAR_DEVICE_NAME
$mac = $env:NIMBLEBAR_DEVICE_MAC
& $adb shell am broadcast -a nimblebar.CONNECT_AUDIO --es mac "$mac" --es name "'$name'"
exit $LASTEXITCODE
