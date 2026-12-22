import CoreGraphics

/// Physical ANSI Mac key positions to Windows virtual-key codes.
/// Text layout is determined by Windows; IME/Unicode composition is not transmitted here.
enum KeyMapping {
    static let virtualKeys: [UInt16: UInt32] = [
        0: 65, 1: 83, 2: 68, 3: 70, 4: 72, 5: 71, 6: 90, 7: 88, 8: 67, 9: 86, 11: 66,
        12: 81, 13: 87, 14: 69, 15: 82, 16: 89, 17: 84, 18: 49, 19: 50, 20: 51, 21: 52,
        22: 54, 23: 53, 24: 187, 25: 57, 26: 55, 27: 189, 28: 56, 29: 48, 30: 221,
        31: 79, 32: 85, 33: 219, 34: 73, 35: 80, 36: 13, 37: 76, 38: 74, 39: 222,
        40: 75, 41: 186, 42: 220, 43: 188, 44: 191, 45: 78, 46: 77, 47: 190, 48: 9,
        49: 32, 50: 192, 51: 8, 53: 27, 54: 92, 55: 91, 56: 160, 57: 20, 58: 164,
        59: 162, 60: 161, 61: 165, 62: 163, 65: 110, 67: 106, 69: 107, 71: 144,
        75: 111, 76: 13, 78: 109, 81: 187, 82: 96, 83: 97, 84: 98, 85: 99, 86: 100,
        87: 101, 88: 102, 89: 103, 91: 104, 92: 105, 96: 116, 97: 117, 98: 118,
        99: 114, 100: 119, 101: 120, 103: 122, 105: 124, 106: 127, 107: 125,
        109: 121, 111: 123, 113: 126, 115: 36, 116: 33, 117: 46, 118: 115, 119: 35,
        120: 113, 121: 34, 122: 112, 123: 37, 124: 39, 125: 40, 126: 38,
    ]
    static func virtualKey(_ macCode: UInt16) -> UInt32? { virtualKeys[macCode] }
    static func modifierFlag(_ code: UInt16) -> CGEventFlags? {
        switch code {
        case 54, 55: return .maskCommand
        case 56, 60: return .maskShift
        case 58, 61: return .maskAlternate
        case 59, 62: return .maskControl
        default: return nil
        }
    }
    static func isEmergency(code: UInt16, flags: CGEventFlags) -> Bool {
        code == 53 && flags.contains(.maskControl) && flags.contains(.maskAlternate)
    }
    /// Control＋Option＋L keeps the pointer on the computer it is on.
    static func isPointerLock(code: UInt16, flags: CGEventFlags) -> Bool {
        code == 37 && flags.contains(.maskControl) && flags.contains(.maskAlternate)
            && !flags.contains(.maskCommand) && !flags.contains(.maskShift)
    }
}
