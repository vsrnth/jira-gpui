import XCTest

final class JiraDeskUITests: XCTestCase {
    private var app: XCUIApplication!

    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    override func tearDownWithError() throws {
        if let app, app.state != .notRunning {
            app.terminate()
        }
    }

    func testNshOnboardingFixture() throws {
        try launchNshFixture(scenario: "onboarding")
        let window = try require(app.windows.firstMatch, "NSH onboarding fixture window")
        XCTAssertTrue(app.staticTexts["Jira Desk"].waitForExistence(timeout: 5))

        let siteGroup = try require(app.groups["onboarding-site"], "Jira site input group")
        let emailGroup = try require(app.groups["onboarding-email"], "Atlassian email input group")
        let tokenGroup = try require(app.groups["onboarding-token"], "scoped API token input group")
        let site = try require(siteGroup.descendants(matching: .textField).firstMatch, "Jira site field")
        let email = try require(emailGroup.descendants(matching: .textField).firstMatch, "Atlassian email field")
        let token = try require(tokenGroup.secureTextFields.firstMatch, "scoped API token field")
        let connect = try require(app.buttons["connect-to-jira"], "Connect to Jira")
        XCTAssertFalse(connect.isEnabled, "fixture connection must remain inert")
        site.click()
        site.typeText("\n")
        XCTAssertFalse(connect.isEnabled, "Enter must not submit or enable fixture connection")
        XCTAssertTrue(siteGroup.exists, "Enter must leave onboarding mounted")

        for (element, name) in [(site, "site"), (email, "email"), (token, "token"), (connect, "connect")] {
            assertFiniteBounded(element.frame, name: "NSH onboarding \(name)")
            XCTAssertTrue(window.frame.contains(element.frame), "\(name) must remain inside the native window")
        }

        let screenshot = XCTAttachment(screenshot: window.screenshot())
        screenshot.name = "nsh-onboarding-window"
        screenshot.lifetime = .keepAlways
        add(screenshot)
    }

    func testNshWorkspaceFixture() throws {
        try launchNshFixture(scenario: "workspace")
        let window = try require(app.windows.firstMatch, "NSH workspace fixture window")
        let issues = try require(app.buttons["nav-issues"], "Issues navigation")
        let activity = try require(app.buttons["nav-updates"], "Activity navigation")
        let settings = try require(app.buttons["nav-settings"], "Settings navigation")
        XCTAssertTrue(issues.isSelected, "Issues should be selected at workspace startup")
        assertBounded(issues, inside: window, name: "Issues navigation")

        let listToolbar = try require(app.groups["issues-list-toolbar"], "issue list search and filter toolbar")
        assertBounded(listToolbar, inside: window, name: "issue list toolbar")
        let searchNode = listToolbar.descendants(matching: .any)["issues-search"]
        let searchField: XCUIElement
        if searchNode.waitForExistence(timeout: 2) {
            searchField = searchNode.elementType == .textField
                ? searchNode
                : try require(searchNode.descendants(matching: .textField).firstMatch, "issue search input")
        } else {
            searchField = try require(listToolbar.textFields["Issue key or summary"], "issue search input")
        }
        assertBounded(searchField, inside: window, name: "issue search field")
        let allFilter = try require(app.buttons["Filter issues: All"], "All issues filter")
        let todoFilter = try require(app.buttons["Filter issues: To do"], "To do issues filter")
        let widen = try require(app.buttons["split-pane-widen"], "Widen list pane")
        let narrow = try require(app.buttons["split-pane-narrow"], "Narrow list pane")
        assertBounded(widen, inside: window, name: "Widen list pane control")
        assertBounded(narrow, inside: window, name: "Narrow list pane control")
        XCTAssertTrue(listToolbar.frame.contains(widen.frame), "pane width controls should live with the issue list toolbar")
        XCTAssertTrue(listToolbar.frame.contains(narrow.frame), "pane width controls should live with the issue list toolbar")
        let initialToolbarWidth = listToolbar.frame.width
        widen.click()
        XCTAssertTrue(waitForWidth(of: listToolbar, greaterThan: initialToolbarWidth + 8),
                      "Widen should increase the list toolbar width")
        narrow.click()
        XCTAssertTrue(waitForWidth(of: listToolbar, within: 8, of: initialToolbarWidth),
                      "Narrow should restore the list toolbar width")
        XCTAssertTrue(allFilter.isSelected, "All issues should be the initial filter")
        searchField.click()
        searchField.typeText("DESK-179")
        let searchedIssue = try require(
            app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Open DESK-179:")).firstMatch,
            "issue returned by key search"
        )
        XCTAssertFalse(app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Open DESK-184:")).firstMatch.exists,
                       "search should exclude non-matching fixture issues")
        assertBounded(searchedIssue, inside: window, name: "searched issue row")
        searchField.click()
        searchField.typeKey("a", modifierFlags: .command)
        searchField.typeKey(.delete, modifierFlags: [])
        todoFilter.click()
        XCTAssertTrue(todoFilter.isSelected, "To do filter should expose selected state")
        XCTAssertTrue(searchedIssue.waitForExistence(timeout: 3), "the fixture To do issue should remain discoverable")
        XCTAssertFalse(app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Open DESK-184:")).firstMatch.exists)
        allFilter.click()
        XCTAssertTrue(allFilter.isSelected, "All filter should restore the complete cached issue list")

        let firstIssue = try require(
            app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Open DESK-184:")).firstMatch,
            "first cached issue row"
        )
        assertBounded(firstIssue, inside: window, name: "first cached issue row")
        XCTAssertGreaterThan(firstIssue.frame.height, 44, "issue rows should have a usable target")
        firstIssue.click()
        XCTAssertTrue(app.staticTexts["Surface Jira update notifications in the desktop feed"].waitForExistence(timeout: 3))
        XCTAssertTrue(firstIssue.isSelected, "the opened issue row should expose its selected state")
        XCTAssertFalse(searchedIssue.isSelected, "other cached rows should remain unselected")

        let properties = try require(app.groups["issue-detail-properties"], "grouped issue metadata")
        assertBounded(properties, inside: window, name: "issue detail properties")
        XCTAssertGreaterThan(properties.frame.height, 60, "metadata should occupy a visible grouped region")
        XCTAssertGreaterThan(properties.descendants(matching: .staticText).count, 3,
                             "properties group should expose multiple metadata values")
        let actions = try require(app.groups["issue-detail-actions"], "outlined issue action group")
        assertBounded(actions, inside: window, name: "issue detail actions")
        XCTAssertGreaterThan(actions.frame.width, 240, "action group should have usable width")
        XCTAssertGreaterThan(actions.descendants(matching: .button).count, 2,
                             "the grouped action surface should expose issue actions")

        let divider = try require(app.descendants(matching: .any)["issues-list-detail-divider"], "issue list/detail divider")
        assertBounded(divider, inside: window, name: "issue list/detail region")
        XCTAssertGreaterThan(divider.frame.height, 300, "desktop split should fill the workspace height")
        attachWindowScreenshot(named: "nsh-workspace-issue-detail", window: window)

        let sidebar = try require(app.descendants(matching: .any)["shell-sidebar"], "desktop navigation sidebar")
        assertBounded(sidebar, inside: window, name: "desktop navigation rail")
        XCTAssertGreaterThanOrEqual(sidebar.frame.width, 220)
        XCTAssertLessThanOrEqual(sidebar.frame.width, 260)
        let toggle = try require(app.buttons["toggle-sidebar"], "navigation rail toggle")
        toggle.click()
        XCTAssertLessThanOrEqual(sidebar.frame.width, 80, "collapsed rail should remain compact")
        toggle.click()
        XCTAssertGreaterThanOrEqual(sidebar.frame.width, 220, "navigation rail should restore its full width")
        attachWindowScreenshot(named: "nsh-workspace-sidebar", window: window)

        activity.click()
        XCTAssertTrue(activity.isSelected)
        let team = try require(app.buttons["nav-team"], "Team tracker navigation")
        team.click()
        XCTAssertTrue(team.isSelected)
        activity.click()
        let account = try require(app.buttons["shell-account"], "Account settings affordance")
        account.click()
        attachWindowScreenshot(named: "nsh-account-settings", window: window)
        XCTAssertTrue(waitForSelected(settings, timeout: 4), "Account should open Settings without signing out")
    }

    func testNshCompactWorkspaceFixture() throws {
        try launchNshFixture(scenario: "workspace-compact")
        let window = try require(app.windows.firstMatch, "compact NSH fixture window")
        XCTAssertLessThanOrEqual(window.frame.width, 800, "fixture must use a narrow native window")
        XCTAssertFalse(app.descendants(matching: .any)["shell-sidebar"].exists)

        let issues = try require(app.buttons["nav-issues"], "compact Issues navigation")
        let activity = try require(app.buttons["nav-updates"], "compact Activity navigation")
        let team = try require(app.buttons["nav-team"], "compact Team navigation")
        let settings = try require(app.buttons["nav-settings"], "compact Settings navigation")
        for (element, name) in [(issues, "Issues"), (activity, "Activity"), (team, "Team"), (settings, "Settings")] {
            assertBounded(element, inside: window, name: "compact \(name) navigation")
        }
        XCTAssertTrue(issues.isSelected)
        let listToolbar = try require(app.groups["issues-list-toolbar"], "compact issue list search and filters")
        assertBounded(listToolbar, inside: window, name: "compact issue list toolbar")
        XCTAssertTrue(listToolbar.descendants(matching: .any)["issues-search"].exists
                      || listToolbar.textFields["Issue key or summary"].exists)
        XCTAssertTrue(app.buttons["Filter issues: All"].exists)

        let firstIssue = try require(
            app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Open DESK-184:")).firstMatch,
            "compact first cached issue row"
        )
        assertBounded(firstIssue, inside: window, name: "compact cached issue row")
        firstIssue.click()
        XCTAssertTrue(app.staticTexts["Surface Jira update notifications in the desktop feed"].waitForExistence(timeout: 3))
        let back = try require(app.buttons["Back to issue list"], "compact detail back action")
        assertBounded(back, inside: window, name: "compact detail back action")
        XCTAssertFalse(app.descendants(matching: .any)["issues-list-detail-divider"].exists)
        attachWindowScreenshot(named: "nsh-compact-issue-detail", window: window)
        back.click()
        XCTAssertTrue(firstIssue.waitForExistence(timeout: 3), "Back should restore the compact issue list")
        XCTAssertTrue(listToolbar.waitForExistence(timeout: 3), "Back should restore search and filters")
        XCTAssertTrue(app.buttons["Filter issues: To do"].exists)

        activity.click()
        XCTAssertTrue(activity.isSelected)
        team.click()
        XCTAssertTrue(team.isSelected)
        settings.click()
        XCTAssertTrue(settings.isSelected)
        attachWindowScreenshot(named: "nsh-compact-workspace-navigation", window: window)
    }

    private func launchNshFixture(scenario: String) throws {
        let productsDirectory = Bundle(for: JiraDeskUITests.self).bundleURL
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
        let appURL = productsDirectory.appendingPathComponent("Jira Desk UI Automation.app", isDirectory: true)
        let dataURL = productsDirectory.appendingPathComponent("Jira Desk UI Automation Data", isDirectory: true)
        let stateURL = productsDirectory.appendingPathComponent("Jira Desk UI Automation State", isDirectory: true)
        guard FileManager.default.fileExists(atPath: appURL.path) else {
            XCTFail("NSH fixture app is missing beside the XCTest runner")
            throw NSError(domain: "JiraDeskUITests", code: 12)
        }
        app = XCUIApplication(url: appURL)
        app.launchArguments = ["--fixture", scenario]
        app.launchEnvironment = [
            "HOME": dataURL.path,
            "XDG_DATA_HOME": dataURL.path,
            "XDG_STATE_HOME": stateURL.path,
            "JIRA_BASE_URL": "",
            "JIRA_CLOUD_ID": "",
            "JIRA_SITE_ID": "",
            "JIRA_EMAIL": "",
            "JIRA_API_TOKEN": "",
        ]
        app.launch()
        guard app.wait(for: .runningForeground, timeout: 8) else {
            XCTFail("Jira Desk NSH fixture did not reach the foreground")
            throw NSError(domain: "JiraDeskUITests", code: 13)
        }
    }

    private func assertBounded(_ element: XCUIElement, inside window: XCUIElement, name: String) {
        assertFiniteBounded(element.frame, name: name)
        XCTAssertTrue(window.frame.contains(element.frame), "\(name) must remain inside the native window")
    }

    private func assertFiniteBounded(_ frame: CGRect, name: String) {
        XCTAssertTrue(frame.minX.isFinite && frame.maxX.isFinite && frame.minY.isFinite && frame.maxY.isFinite,
                      "\(name) frame should remain finite")
        XCTAssertGreaterThan(frame.width, 0, "\(name) should have visible width")
        XCTAssertGreaterThan(frame.height, 0, "\(name) should have visible height")
        XCTAssertLessThan(frame.width, 2_000, "\(name) width should remain bounded")
        XCTAssertLessThan(frame.height, 1_000, "\(name) height should remain bounded")
    }

    private func attachWindowScreenshot(named name: String, window: XCUIElement) {
        let screenshot = XCTAttachment(screenshot: window.screenshot())
        screenshot.name = name
        screenshot.lifetime = .keepAlways
        add(screenshot)
    }

    private func waitForWidth(of element: XCUIElement, greaterThan threshold: CGFloat) -> Bool {
        let expectation = XCTNSPredicateExpectation(
            predicate: NSPredicate { object, _ in
                guard let element = object as? XCUIElement else { return false }
                return element.frame.width > threshold
            },
            object: element
        )
        return XCTWaiter.wait(for: [expectation], timeout: 3) == .completed
    }

    private func waitForWidth(of element: XCUIElement, within tolerance: CGFloat, of expected: CGFloat) -> Bool {
        let expectation = XCTNSPredicateExpectation(
            predicate: NSPredicate { object, _ in
                guard let element = object as? XCUIElement else { return false }
                return abs(element.frame.width - expected) <= tolerance
            },
            object: element
        )
        return XCTWaiter.wait(for: [expectation], timeout: 3) == .completed
    }

    private func waitForSelected(_ element: XCUIElement, timeout: TimeInterval) -> Bool {
        let expectation = XCTNSPredicateExpectation(
            predicate: NSPredicate { object, _ in
                (object as? XCUIElement)?.isSelected == true
            },
            object: element
        )
        return XCTWaiter.wait(for: [expectation], timeout: timeout) == .completed
    }

    private func require(_ element: XCUIElement, _ identifier: String) throws -> XCUIElement {
        guard element.waitForExistence(timeout: 8) else {
            XCTFail("Missing accessibility node: \(identifier)")
            throw NSError(domain: "JiraDeskUITests", code: 1)
        }
        return element
    }
}
