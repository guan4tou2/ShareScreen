#pragma once
// What the Home connection diagram shows. Mirrors ConnectionModel in the Mac app
// (WorkspaceChrome.swift) and uses the same shared strings from workspace_ui.hpp.
#include <string>
#include "workspace_ui.hpp"

namespace sharescreen {
enum class Link { none, waiting, connected, active };
enum class Stage { done, current, pending };

struct Connection {
    std::wstring peer;  // empty: no device chosen yet
    Link link = Link::none;
    std::wstring label, hint;
};

// This computer controls another one.
inline Connection controllerConnection(const std::wstring& peer, bool paired, bool busy, bool connected) {
    using namespace WorkspaceUI;
    Connection c;
    c.peer = peer.empty() && paired ? pairedDevice : peer;
    if (connected) {
        c.link = Link::active;c.label = stageControl;c.hint = linkActiveHint;
    } else if (busy) {
        c.link = Link::waiting;c.label = linkConnecting;c.hint = linkConnectingHint;
    } else {
        c.link = Link::none;c.label = linkNone;c.hint = c.peer.empty() ? linkNoneHint : linkIdleHint;
    }
    return c;
}

// Another computer controls this one. phase is the pairing phase from the agent.
// controlling: the receiver applied remote input in the last few seconds.
inline Connection receiverConnection(bool live, bool sharing, const std::string& phase, const std::wstring& requester,
                                     bool controlling = false) {
    using namespace WorkspaceUI;
    Connection c;
    if (live) {
        c.peer = requester.empty() ? std::wstring(otherComputer) : requester;
        c.link = Link::active;c.label = controlling ? hostControlling : hostActive;c.hint = L"按 Ctrl＋Alt＋Escape 立即停止";
    } else if (phase == "pending" || phase == "approving") {
        c.peer = requester;c.link = Link::waiting;c.label = hostWaitCode;c.hint = hostRequestHint;
    } else if (phase == "offering") {
        c.link = Link::waiting;c.label = hostWaitCode;c.hint = hostWaitHint;
    } else if (sharing) {
        c.link = Link::waiting;c.label = hostWaitPeer;c.hint = hostWaitHint;
    } else {
        c.label = hostIdle;c.hint = hostIdleHint;
    }
    return c;
}

// Index of the current stage (0..3; 3 means every stage is done).
inline int controllerStage(bool paired, bool connected) { return connected ? 3 : paired ? 1 : 0; }
inline int receiverStage(bool paired, bool live) { return live ? 3 : paired ? 1 : 0; }
inline Stage stageMark(int index, int at) { return index < at ? Stage::done : index == at ? Stage::current : Stage::pending; }
}  // namespace sharescreen
