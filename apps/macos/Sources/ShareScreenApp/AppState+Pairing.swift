import AppKit
import SwiftUI

/// 配對與信任：本機身分、六位配對碼、手動憑證、撤銷。
extension AppState {
    func createIdentity() {
        disconnect()
        let reply = session.identity()
        if reply["ok"] as? Bool == true {
            ownFingerprint = reply["fingerprint"] as? String ?? ""
            ownCertificatePath = reply["certificate_path"] as? String ?? ""
            connectionMessage = "本機身分已建立；請將公開憑證交給對方並核對指紋"
        } else {
            connectionMessage = reply["error"] as? String ?? "身分建立失敗"
        }
    }
    func beginQuickPair() {
        let code = pairingCode.trimmingCharacters(in: .whitespacesAndNewlines)
        guard code.count == 6, code.utf8.allSatisfy({ (48...57).contains($0) }) else {
            pairingMessage = "請輸入對方顯示的六位配對碼"
            return
        }
        guard let endpoints = PairingBridge.endpoints(remoteAddress) else {
            pairingMessage = "請先尋找裝置，或輸入它顯示的區網 IPv4 位址"
            return
        }
        disconnect()
        guard
            let client = PairingBridge(
                directory: store.directory + "/identity", address: endpoints.pair, code: code,
                name: Host.current().localizedName ?? "Mac")
        else {
            pairingMessage = "無法開始配對，請確認對方已顯示配對碼"
            return
        }
        remoteAddress = endpoints.control
        pairing = client
        pairingPhase = .connecting
        pairingMessage = "正在驗證配對碼…"
        pairingCode = ""
        let timer = Timer(timeInterval: 0.2, repeats: true) { [weak self] _ in self?.pollPairing() }
        RunLoop.main.add(timer, forMode: .common)
        pairingTimer = timer
    }
    func pollPairing() {
        guard let snapshot = pairing?.status() else {
            cancelQuickPair()
            pairingPhase = .failed
            pairingMessage = "無法讀取配對狀態，請重試"
            return
        }
        pairingPhase = snapshot.pairingPhase
        pairingMessage = snapshot.message
        if snapshot.pairingPhase == .complete {
            guard let fingerprint = snapshot.peer_fingerprint, fingerprint.count == 64 else {
                cancelQuickPair()
                pairingPhase = .failed
                pairingMessage = "配對結果無效"
                return
            }
            let firstDevice = PairingFlow.enablesAutomaticConnection(pairedBefore: deviceProfiles.count)
            if firstDevice { automaticConnection = true }
            if expectedFingerprint == fingerprint {
                saveConnectionSettings()
            } else {
                selectProfile(fingerprint, pairedNow: true)
            }
            pairingTimer?.invalidate()
            pairingTimer = nil
            pairing = nil
            // Pairing already proved the address answers. Connecting grants no
            // input or video, so save the user a step; control still needs a click.
            if PairingFlow.connectsAfterPairing(address: remoteAddress, state: connectionState) {
                connect()
                connectionMessage = firstDevice ? "已記住此裝置並開啟自動連線，正在連線…" : "已記住此裝置，正在連線…"
            } else {
                connectionMessage = "已記住此裝置；請啟動對方共享後點連線"
                // Automatic connection was just turned on: start looking for the device now.
                if firstDevice { findWindows() }
            }
        } else if snapshot.phase == "error" {
            pairingTimer?.invalidate()
            pairingTimer = nil
            pairing = nil
        }
    }
    func cancelQuickPair() {
        guard pairing != nil || pairingTimer != nil else { return }
        pairingTimer?.invalidate()
        pairingTimer = nil
        pairing = nil
        pairingCode = ""
        pairingPhase = .idle
        pairingMessage = "已取消配對；已配對裝置不受影響"
    }
    func trustPeer(certificate: String? = nil, fingerprint: String? = nil) {
        disconnect()
        let certificate = certificate ?? peerCertificate
        let fingerprint = (fingerprint ?? expectedFingerprint).trimmingCharacters(in: .whitespacesAndNewlines)
            .lowercased()
        guard !certificate.isEmpty, !fingerprint.isEmpty else {
            connectionMessage = "請選擇對方公開憑證並輸入已核對的指紋"
            return
        }
        let reply = session.trust(certificate: certificate, fingerprint: fingerprint)
        connectionMessage =
            reply["ok"] as? Bool == true ? "已信任此裝置身分；對方也須信任本機公開憑證" : reply["error"] as? String ?? "配對失敗"
        if reply["ok"] as? Bool == true {
            if expectedFingerprint == fingerprint {
                saveConnectionSettings()
            } else {
                selectProfile(fingerprint, pairedNow: true)
            }
        }
    }
    /// This Mac showed the code and the other computer entered it. Remember that computer the same
    /// way as when this Mac enters the code, so either side can start the pairing. Its address is
    /// left to discovery; nothing connects until a person chooses a role.
    func rememberPairedPeer(_ fingerprint: String, name: String) {
        let fingerprint = fingerprint.lowercased()
        guard fingerprint.count == 64, fingerprint.allSatisfy(\.isHexDigit) else { return }
        if expectedFingerprint != fingerprint {
            let known = deviceProfiles[fingerprint] != nil
            selectProfile(fingerprint, pairedNow: true)
            if !known { remoteAddress = "" }
        }
        if !name.isEmpty { peerDisplayName = String(name.prefix(64)) }
        saveConnectionSettings()
    }
    /// Removes a paired computer from the device list. The one in use is disconnected first.
    func forgetDevice(_ fingerprint: String) {
        if fingerprint == expectedFingerprint {
            revokePeer()
            return
        }
        let reply = session.revoke(fingerprint: fingerprint)
        guard reply["ok"] as? Bool == true else {
            connectionMessage = reply["error"] as? String ?? "移除失敗"
            return
        }
        deviceProfiles.removeValue(forKey: fingerprint)
        saveConnectionSettings()
        connectionMessage = "已移除此裝置；下次連線需重新配對"
    }
    func revokePeer() {
        disconnect()
        let reply = session.revoke(fingerprint: expectedFingerprint)
        connectionMessage = reply["ok"] as? Bool == true ? "已撤銷此裝置的信任" : reply["error"] as? String ?? "撤銷失敗"
        if reply["ok"] as? Bool == true {
            deviceProfiles.removeValue(forKey: expectedFingerprint)
            expectedFingerprint = ""
            peerDisplayName = ""
            saveConnectionSettings()
            pairingPhase = .idle
            pairingMessage = "已忘記裝置；下次連線需重新配對"
        }
    }
}
