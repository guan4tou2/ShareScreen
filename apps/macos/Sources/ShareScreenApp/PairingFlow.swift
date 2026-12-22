/// Decisions in the pairing flow that do not depend on UI state.
enum PairingFlow {
    /// Connect right after pairing when the paired address is known and no
    /// other connection is in progress. Connecting starts no control.
    static func connectsAfterPairing(address: String, state: String) -> Bool {
        !address.trimmingCharacters(in: .whitespaces).isEmpty && ["disconnected", "error"].contains(state)
    }
    /// The first paired device turns on automatic connection, so the next launch or wake
    /// reconnects without a click. Pairing another device keeps the user's own choice.
    static func enablesAutomaticConnection(pairedBefore: Int) -> Bool { pairedBefore == 0 }
}

/// The three pairing steps as the controller sees them. The other computer's
/// part is named in each step, so neither screen needs the manual.
enum PairingGuide {
    enum Step: Int, CaseIterable, Identifiable {
        case chooseDevice, enterCode, approve
        var id: Int { rawValue }
        var title: String {
            switch self {
            case .chooseDevice: return WorkspaceUI.pairStepChoose
            case .enterCode: return WorkspaceUI.pairStepCode
            case .approve: return WorkspaceUI.pairStepApprove
            }
        }
        var detail: String {
            switch self {
            case .chooseDevice: return WorkspaceUI.pairStepChooseHint
            case .enterCode: return WorkspaceUI.pairStepCodeHint
            case .approve: return WorkspaceUI.pairStepApproveHint
            }
        }
    }
    static func busy(_ phase: String) -> Bool { ["connecting", "waiting_approval"].contains(phase) }

    static func current(hasAddress: Bool, phase: String) -> Step {
        if busy(phase) { return .approve }
        return hasAddress ? .enterCode : .chooseDevice
    }
    /// Pairing starts by itself once a device is chosen and all six digits are in.
    static func submits(code: String, hasAddress: Bool, phase: String) -> Bool {
        code.count == 6 && code.utf8.allSatisfy { (48...57).contains($0) } && hasAddress && !busy(phase)
    }
    /// With exactly one device on the network there is nothing to choose.
    static func onlyChoice<Device>(_ devices: [Device], hasAddress: Bool) -> Device? {
        !hasAddress && devices.count == 1 ? devices[0] : nil
    }
}
