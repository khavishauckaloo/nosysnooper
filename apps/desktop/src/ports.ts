/** The sockets that can be watched: id, settings prefix, short name, switch label, what it covers. */
export const PORTS = [
  ["usb", "usb", "USB", "Alert on USB devices", "Drives, phones, keyboards, adapters and other devices on a USB port."],
  ["display", "display", "Screen cable", "Alert on screen cables", "HDMI, DisplayPort and similar. The laptop's own screen is not counted."],
  ["headphones", "headphone", "Headphones", "Alert on headphones", "The headphone or headset socket. USB and Bluetooth sets are not sockets."],
  ["cable", "cable", "Network cable", "Alert on the network cable", "A wired network connection, by cable."],
  ["sd_card", "sdcard", "SD card", "Alert on SD cards", "A built-in card slot or a card reader."],
  ["type_c", "typec", "Type-C", "Alert on Type-C devices", "Only where the computer reports its Type-C sockets. The same plug may also count as USB, charger or screen."],
] as const;
