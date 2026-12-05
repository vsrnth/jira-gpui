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

        let firstIssue = try require(
            app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Open DESK-184:")).firstMatch,
            "first cached issue row"
        )
        assertBounded(firstIssue, inside: window, name: "first cached issue row")
        XCTAssertGreaterThan(firstIssue.frame.height, 44, "issue rows should have a usable target")
        firstIssue.click()
        XCTAssertTrue(app.staticTexts["Surface Jira update notifications in the desktop feed"].waitForExistence(timeout: 3))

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
        XCTAssertTrue(settings.isSelected, "Account should open Settings without signing out")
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

    private func require(_ element: XCUIElement, _ identifier: String) throws -> XCUIElement {
        guard element.waitForExistence(timeout: 8) else {
            XCTFail("Missing accessibility node: \(identifier)")
            throw NSError(domain: "JiraDeskUITests", code: 1)
        }
        return element
    }
}
