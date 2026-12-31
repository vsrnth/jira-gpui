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
        let siteLabel = try require(app.staticTexts["Jira site"], "visible Jira site label")
        let emailLabel = try require(app.staticTexts["Atlassian email"], "visible Atlassian email label")
        let tokenLabel = try require(app.staticTexts["Scoped API token"], "visible scoped token label")
        let site = try require(siteGroup.descendants(matching: .textField).firstMatch, "Jira site field")
        let email = try require(emailGroup.descendants(matching: .textField).firstMatch, "Atlassian email field")
        let token = try require(tokenGroup.secureTextFields.firstMatch, "scoped API token field")
        let remember = try require(app.checkBoxes["remember-credentials"], "remember credentials checkbox")
        XCTAssertTrue(remember.label.contains("Remember securely in system keyring"),
                      "the checkbox should keep its visible label in the same accessible control")
        let connect = try require(app.buttons["connect-to-jira"], "Connect to Jira")
        assertBounded(remember, inside: window, name: "remember credentials checkbox")
        XCTAssertTrue((remember.value as? String) == "1" || (remember.value as? Int) == 1,
                      "remember credentials should start checked")
        remember.click()
        XCTAssertTrue((remember.value as? String) == "0" || (remember.value as? Int) == 0,
                      "the checkbox should expose its unchecked state")
        remember.click()
        XCTAssertTrue((remember.value as? String) == "1" || (remember.value as? Int) == 1,
                      "the checkbox should return to checked")
        for (label, field, name) in [
            (siteLabel, site, "site"),
            (emailLabel, email, "email"),
            (tokenLabel, token, "token"),
        ] {
            assertBounded(label, inside: window, name: "\(name) sign-in label")
            assertBounded(field, inside: window, name: "\(name) sign-in field")
            XCTAssertLessThan(label.frame.minY, field.frame.minY,
                              "the \(name) label should remain above its input")
            XCTAssertLessThanOrEqual(label.frame.maxY, field.frame.minY + 4,
                                     "the \(name) label should not overlap its input")
            XCTAssertGreaterThanOrEqual(field.frame.minX, label.frame.minX - 2,
                                        "the \(name) field should stay aligned with its label")
        }
        XCTAssertLessThan(siteLabel.frame.minY, emailLabel.frame.minY,
                          "sign-in fields should retain their vertical order")
        XCTAssertLessThan(emailLabel.frame.minY, tokenLabel.frame.minY,
                          "sign-in fields should retain their vertical order")
        XCTAssertFalse(connect.isEnabled, "fixture connection must remain inert")
        site.click()
        site.typeText("\n")
        XCTAssertFalse(connect.isEnabled, "Enter must not enable fixture connection")
        XCTAssertTrue(siteGroup.exists, "Enter must leave onboarding mounted")
        XCTAssertTrue(siteLabel.exists && emailLabel.exists && tokenLabel.exists,
                      "field labels should remain visible after Enter")
        XCTAssertTrue(site.exists && email.exists && token.exists,
                      "all sign-in inputs should remain available after validation")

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

        let workspaceTitle = try require(app.descendants(matching: .any)["issues-workspace-title"], "Issues workspace title")
        assertBounded(workspaceTitle, inside: window, name: "Issues workspace title")
        XCTAssertTrue(workspaceTitle.label == "Issues" || (workspaceTitle.value as? String) == "Issues",
                      "the desktop toolbar should identify the Issues workspace through its label or value")

        let listToolbar = try require(app.groups["issues-list-toolbar"], "issue list search and filter toolbar")
        assertBounded(listToolbar, inside: window, name: "issue list toolbar")
        let sidebar = try require(app.descendants(matching: .any)["shell-sidebar"], "desktop navigation sidebar")
        assertBounded(sidebar, inside: window, name: "desktop navigation rail")
        XCTAssertGreaterThanOrEqual(sidebar.frame.width, 216, "expanded sidebar should retain its intended desktop width")
        XCTAssertLessThanOrEqual(sidebar.frame.width, 244, "expanded sidebar should remain compact")
        let listInset = listToolbar.frame.minX - sidebar.frame.maxX
        XCTAssertGreaterThanOrEqual(listInset, -2, "the issue list should begin beside the navigation rail")
        XCTAssertLessThanOrEqual(listInset, 24, "the issue list should not have a redundant gutter after the navigation rail")
        let legacyContentHeading = app.staticTexts.matching(
            NSPredicate(format: "label == %@ OR value == %@", "Issues", "Issues")
        )
            .allElementsBoundByIndex
            .filter { $0.frame.minY > workspaceTitle.frame.maxY + 2 && $0.frame.maxY < listToolbar.frame.minY }
        XCTAssertTrue(legacyContentHeading.isEmpty, "the list should not repeat the Issues heading below the workspace toolbar")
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
        XCTAssertLessThan(properties.frame.width, window.frame.width * 0.9,
                          "metadata should stay within the detail pane instead of spanning the whole desktop")
        XCTAssertGreaterThan(properties.descendants(matching: .staticText).count, 3,
                             "properties group should expose multiple metadata values")
        let actions = try require(app.groups["issue-detail-actions"], "outlined issue action group")
        assertBounded(actions, inside: window, name: "issue detail actions")
        XCTAssertGreaterThan(actions.frame.width, 240, "action group should have usable width")
        XCTAssertLessThan(actions.frame.width, window.frame.width * 0.9,
                          "issue actions should remain bounded by the detail pane")
        XCTAssertGreaterThan(actions.descendants(matching: .button).count, 2,
                             "the grouped action surface should expose issue actions")
        let commentsToggle = try require(app.buttons["issue-comments-toggle"], "named issue comments disclosure")
        let attachmentsToggle = try require(app.buttons["issue-attachments-toggle"], "named issue attachments disclosure")
        XCTAssertTrue(commentsToggle.label.hasPrefix("Comments,"), "comments disclosure should have a useful accessible name")
        XCTAssertTrue(attachmentsToggle.label.hasPrefix("Attachments,"), "attachments disclosure should have a useful accessible name")
        assertBounded(commentsToggle, inside: window, name: "issue comments disclosure")
        assertBounded(attachmentsToggle, inside: window, name: "issue attachments disclosure")
        // AppKit scroll descendants can report not hittable despite a valid visible accessibility frame.
        XCTAssertTrue(commentsToggle.isEnabled, "comments disclosure should remain actionable")
        XCTAssertTrue(attachmentsToggle.isEnabled, "attachments disclosure should remain actionable")

        let linkedIssues = try require(app.groups["issue-detail-linked-issues"], "bordered linked issues section")
        assertBounded(linkedIssues, inside: window, name: "linked issues section")
        XCTAssertGreaterThan(linkedIssues.frame.height, 50, "linked issues should expose a visible bordered section")
        XCTAssertGreaterThan(linkedIssues.descendants(matching: .button).count, 1,
                             "linked issue relationships should remain accessible as issue links")

        let divider = try require(app.descendants(matching: .any)["issues-list-detail-divider"], "issue list/detail divider")
        assertBounded(divider, inside: window, name: "issue list/detail region")
        XCTAssertGreaterThan(divider.frame.height, 300, "desktop split should fill the workspace height")
        attachWindowScreenshot(named: "nsh-workspace-issue-detail", window: window)

        let toggle = try require(app.buttons["toggle-sidebar"], "navigation rail toggle")
        toggle.click()
        XCTAssertLessThanOrEqual(sidebar.frame.width, 80, "collapsed rail should remain compact")
        toggle.click()
        XCTAssertGreaterThanOrEqual(sidebar.frame.width, 216, "navigation rail should restore its full width")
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
        let accountCategory = try require(
            app.descendants(matching: .any)["settings-category-account"],
            "Settings Jira account category"
        )
        XCTAssertTrue(accountCategory.isSelected, "Account should open the Jira account category")
        assertBounded(accountCategory, inside: window, name: "Settings Jira account category")
        let appearanceCategory = try require(
            app.descendants(matching: .any)["settings-category-appearance"],
            "Settings Appearance tab"
        )
        clickCenter(of: appearanceCategory, in: window)
        XCTAssertTrue(waitForSelected(appearanceCategory, timeout: 3), "Appearance should be explicitly selectable")
        XCTAssertFalse(accountCategory.isSelected, "selecting Appearance should clear Jira account selection")
        assertBounded(appearanceCategory, inside: window, name: "Settings Appearance tab")
        let systemAppearance = try require(
            app.descendants(matching: .any)["appearance-system"],
            "System appearance choice"
        )
        let lightAppearance = try require(
            app.descendants(matching: .any)["appearance-light"],
            "Light appearance choice"
        )
        let darkAppearance = try require(
            app.descendants(matching: .any)["appearance-dark"],
            "Dark appearance choice"
        )
        for (choice, name) in [(systemAppearance, "System"), (lightAppearance, "Light"), (darkAppearance, "Dark")] {
            assertBounded(choice, inside: window, name: "\(name) appearance choice")
        }
        XCTAssertTrue(systemAppearance.isSelected, "System appearance should expose its selected state initially")
        clickCenter(of: lightAppearance, in: window)
        XCTAssertTrue(waitForSelected(lightAppearance, timeout: 3), "Light appearance should expose its selected state")
        XCTAssertFalse(systemAppearance.isSelected, "System appearance should clear its selected state")
        attachWindowScreenshot(named: "nsh-settings-light-appearance", window: window)
        clickCenter(of: darkAppearance, in: window)
        XCTAssertTrue(waitForSelected(darkAppearance, timeout: 3), "Dark appearance should expose its selected state")
        XCTAssertFalse(lightAppearance.isSelected, "Light appearance should clear its selected state")
        attachWindowScreenshot(named: "nsh-settings-dark-appearance", window: window)
    }

    func testNshWideIssueDetailLayoutFixture() throws {
        try launchNshFixture(scenario: "workspace-wide", data: "wide")
        let window = try require(app.windows.firstMatch, "wide issue detail fixture window")
        XCTAssertGreaterThan(window.frame.width, 1900, "fixture should exercise a wide native window")
        let issue = try require(
            app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Open DESK-184:")).firstMatch,
            "wide fixture issue row"
        )
        clickCenter(of: issue, in: window)
        XCTAssertTrue(app.groups["issue-detail-description"].waitForExistence(timeout: 5), "opening the row should show Description")

        let description = try require(app.groups["issue-detail-description"], "Description section")
        let properties = try require(app.groups["issue-detail-properties"], "Issue details section")
        let linked = try require(app.groups["issue-detail-linked-issues"], "Linked issues section")
        for (element, name) in [(description, "Description"), (properties, "Issue details"), (linked, "Linked issues")] {
            assertBounded(element, inside: window, name: name)
        }
        XCTAssertLessThan(description.frame.midX, properties.frame.midX, "Description should occupy the left column")
        XCTAssertGreaterThan(properties.frame.minX, description.frame.minX + description.frame.width * 0.55,
                             "Issue details should occupy a distinct right column")
        XCTAssertLessThanOrEqual(window.frame.maxX - properties.frame.maxX, 100, "Issue details should sit near the window gutter")
        XCTAssertLessThanOrEqual(window.frame.maxX - linked.frame.maxX, 100, "Linked issues should remain in the right column")
        XCTAssertGreaterThan(description.frame.width, 500, "Description should retain substantial reading width")
        XCTAssertLessThan(description.frame.width, window.frame.width * 0.62, "Description should not span the unused right side")

        let paragraphs = app.descendants(matching: .any).matching(identifier: "rich-content-paragraph").allElementsBoundByIndex
        XCTAssertFalse(paragraphs.isEmpty, "canonical rich description should expose paragraph content")
        XCTAssertGreaterThanOrEqual(paragraphs.count, 4, "canonical fixture should include a paragraph and three list paragraphs")
        let longParagraph = try require(app.descendants(matching: .any).matching(identifier: "rich-content-paragraph").firstMatch,
                                       "canonical description paragraph")
        assertBounded(longParagraph, inside: window, name: "canonical description paragraph")
        XCTAssertGreaterThan(longParagraph.frame.height, 44, "long paragraph should wrap onto multiple lines")
        XCTAssertLessThanOrEqual(longParagraph.frame.maxX, description.frame.maxX + 8,
                                 "paragraph should wrap within the Description column")
        attachWindowScreenshot(named: "nsh-issue-detail-wide", window: window, activateApp: true)

        try launchNshFixture(scenario: "workspace-compact", data: "wide")
        let narrowWindow = try require(app.windows.firstMatch, "narrow issue detail fixture window")
        XCTAssertLessThanOrEqual(narrowWindow.frame.width, 800, "narrow fixture should stay compact")
        let narrowIssue = try require(
            app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Open DESK-184:")).firstMatch,
            "narrow fixture issue row"
        )
        clickCenter(of: narrowIssue, in: narrowWindow)
        XCTAssertTrue(app.groups["issue-detail-description"].waitForExistence(timeout: 5), "opening the row should show compact Description")
        let narrowDescription = try require(app.groups["issue-detail-description"], "narrow Description section")
        let narrowProperties = try require(app.groups["issue-detail-properties"], "narrow Issue details section")
        let narrowLinked = try require(app.groups["issue-detail-linked-issues"], "narrow Linked issues section")
        assertBounded(narrowDescription, inside: narrowWindow, name: "narrow Description")
        assertFiniteBounded(narrowProperties.frame, name: "narrow Issue details")
        XCTAssertGreaterThanOrEqual(narrowProperties.frame.minX, narrowWindow.frame.minX - 2,
                                    "narrow Issue details should remain within the horizontal window bounds")
        XCTAssertLessThanOrEqual(narrowProperties.frame.maxX, narrowWindow.frame.maxX + 2,
                                 "narrow Issue details should remain within the horizontal window bounds")
        XCTAssertLessThan(narrowDescription.frame.minY, narrowProperties.frame.minY, "Description should precede Issue details when stacked")
        XCTAssertLessThan(narrowProperties.frame.minY, narrowLinked.frame.minY, "Issue details should precede Linked issues when stacked")
        let narrowParagraph = try require(
            narrowDescription.descendants(matching: .any).matching(identifier: "rich-content-paragraph").firstMatch,
            "narrow canonical description paragraph"
        )
        assertFiniteBounded(narrowParagraph.frame, name: "narrow canonical description paragraph")
        XCTAssertGreaterThan(narrowParagraph.frame.height, 44, "narrow description paragraph should wrap onto multiple lines")
        XCTAssertGreaterThanOrEqual(narrowParagraph.frame.minX, narrowDescription.frame.minX - 2,
                                    "narrow paragraph should stay within Description horizontally")
        XCTAssertLessThanOrEqual(narrowParagraph.frame.maxX, narrowDescription.frame.maxX + 8,
                                 "narrow paragraph should wrap within Description")
        attachWindowScreenshot(named: "nsh-issue-detail-narrow", window: narrowWindow, activateApp: true)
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
        let back = try require(app.buttons["issues-detail-back"], "compact issue detail Back action")
        assertCompactBack(back, inside: window, name: "compact issue detail Back action",
                          accessibleName: "Back to issue list")
        XCTAssertFalse(app.descendants(matching: .any)["issues-list-detail-divider"].exists)
        attachWindowScreenshot(named: "nsh-compact-issue-detail", window: window)
        try verifyCompactCommentOptions(in: window)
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

    func testNshStressCompactFixture() throws {
        try launchNshFixture(scenario: "workspace-compact", data: "worst")
        let window = try require(app.windows.firstMatch, "compact worst-case fixture window")
        XCTAssertLessThanOrEqual(window.frame.width, 800, "fixture must use a narrow native window")

        let issues = try require(app.buttons["nav-issues"], "compact Issues navigation")
        let activity = try require(app.buttons["nav-updates"], "compact Activity navigation")
        let team = try require(app.buttons["nav-team"], "compact Team navigation")
        let settings = try require(app.buttons["nav-settings"], "compact Settings navigation")
        for (element, name) in [(issues, "Issues"), (activity, "Activity"), (team, "Team"), (settings, "Settings")] {
            assertBounded(element, inside: window, name: "compact \(name) navigation")
            XCTAssertGreaterThanOrEqual(element.frame.width, 43.5,
                                        "compact \(name) navigation should be at least 44 points wide")
            XCTAssertGreaterThanOrEqual(element.frame.height, 43.5,
                                        "compact \(name) navigation should be at least 44 points high")
        }
        XCTAssertTrue(issues.isSelected, "Issues should be selected when the workspace opens")
        let refresh = try require(app.buttons["refresh-jira"], "compact Refresh Jira action")
        assertBounded(refresh, inside: window, name: "compact Refresh Jira action")
        XCTAssertEqual(refresh.label, "Refresh Jira", "Refresh should retain its semantic accessible name")

        let listToolbar = try require(app.groups["issues-list-toolbar"], "worst-case issue list toolbar")
        assertBounded(listToolbar, inside: window, name: "worst-case issue list toolbar")
        let stressRow = try require(
            app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "STRESS-1284")).firstMatch,
            "primary worst-case issue row STRESS-1284"
        )
        assertBounded(stressRow, inside: window, name: "worst-case issue row")
        attachWindowScreenshot(named: "nsh-stress-compact-issues", window: window, activateApp: true)

        stressRow.click()
        let properties = try require(app.groups["issue-detail-properties"], "worst-case issue detail properties")
        let detailKey = app.staticTexts.matching(NSPredicate(
                format: "label CONTAINS %@ OR value CONTAINS %@", "STRESS-1284", "STRESS-1284"
            )).firstMatch
        XCTAssertTrue(detailKey.waitForExistence(timeout: 5),
                      "Selecting STRESS-1284 should show its issue detail identity")
        assertBounded(detailKey, inside: window, name: "worst-case issue detail identity")
        assertBounded(properties, inside: window, name: "worst-case issue metadata")
        attachWindowScreenshot(named: "nsh-stress-compact-issue-detail", window: window, activateApp: true)

        activity.click()
        XCTAssertTrue(waitForSelected(activity, timeout: 3), "Activity navigation should become selected")
        let activityToolbar = try require(app.groups["updates-toolbar"], "worst-case Activity toolbar")
        assertBounded(activityToolbar, inside: window, name: "worst-case Activity toolbar")
        let stressUnread = try require(app.buttons["updates-filter-unread"], "worst-case Unread filter")
        let stressAll = try require(app.buttons["updates-filter-all"], "worst-case All filter")
        XCTAssertTrue(stressUnread.label.contains("Unread · 2"), "two unique issues should be unread")
        XCTAssertTrue(stressAll.label.contains("All · 2"), "the fixture should contain two activity issues")
        let unreadEventSummary = app.staticTexts.matching(NSPredicate(
            format: "label CONTAINS %@ OR value CONTAINS %@", "3 unread events", "3 unread events"
        )).firstMatch
        XCTAssertTrue(unreadEventSummary.waitForExistence(timeout: 3),
                      "the Activity summary should retain the distinct total of three unread events")
        attachWindowScreenshot(named: "nsh-stress-compact-activity", window: window, activateApp: true)

        team.click()
        XCTAssertTrue(waitForSelected(team, timeout: 3), "Team navigation should become selected")
        let teamList = try require(app.descendants(matching: .any)["team-compact-list"], "worst-case compact Team list")
        assertBounded(teamList, inside: window, name: "worst-case compact Team list")
        attachWindowScreenshot(named: "nsh-stress-compact-team", window: window, activateApp: true)

        settings.click()
        XCTAssertTrue(waitForSelected(settings, timeout: 3), "Settings navigation should become selected")
        let appearanceCategory = try require(
            app.descendants(matching: .any)["settings-category-appearance"],
            "Settings appearance category"
        )
        assertBounded(appearanceCategory, inside: window, name: "Settings appearance category")
        attachWindowScreenshot(named: "nsh-stress-compact-settings", window: window, activateApp: true)

        issues.click()
        XCTAssertTrue(waitForSelected(issues, timeout: 3), "Issues navigation should return to the issue list")
        let emptyData = try require(app.buttons["fixture-data-empty"], "Empty fixture dataset selector")
        emptyData.click()
        XCTAssertTrue(waitForSelected(emptyData, timeout: 3), "Empty fixture dataset should become selected")
        XCTAssertTrue(app.staticTexts["No cached issues"].waitForExistence(timeout: 3),
                      "Empty fixture data should expose the empty list state")

        let oneData = try require(app.buttons["fixture-data-one"], "One fixture dataset selector")
        oneData.click()
        XCTAssertTrue(waitForSelected(oneData, timeout: 3), "One fixture dataset should become selected")
        let oneIssue = try require(
            app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "ONCE-1")).firstMatch,
            "single issue from One fixture data"
        )
        assertBounded(oneIssue, inside: window, name: "single fixture issue row")
        attachWindowScreenshot(named: "nsh-stress-compact-one-issue", window: window, activateApp: true)

        let largeData = try require(app.buttons["fixture-data-large"], "Large fixture dataset selector")
        largeData.click()
        XCTAssertTrue(waitForSelected(largeData, timeout: 3), "Large fixture dataset should become selected")
        let largeCount = app.staticTexts.matching(NSPredicate(
            format: "label == %@ OR value == %@", "1284 cached issues", "1284 cached issues"
        )).firstMatch
        XCTAssertTrue(largeCount.waitForExistence(timeout: 5),
                      "Large fixture data should expose its bounded 1284 issue toolbar count")

        let worstData = try require(app.buttons["fixture-data-worst"], "Worst case fixture dataset selector")
        worstData.click()
        XCTAssertTrue(waitForSelected(worstData, timeout: 3), "Worst case fixture dataset should be restored")
        XCTAssertTrue(app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "STRESS-1284"))
            .firstMatch.waitForExistence(timeout: 3), "Worst case issue data should be restored after switching")
    }

    func testNshActivityTeamFixture() throws {
        try launchNshFixture(scenario: "workspace")
        let window = try require(app.windows.firstMatch, "Activity and Team fixture window")
        let activity = try require(app.buttons["nav-updates"], "Activity navigation")
        let team = try require(app.buttons["nav-team"], "Team navigation")

        activity.click()
        XCTAssertTrue(activity.isSelected)
        let toolbar = try require(app.groups["updates-toolbar"], "Activity filters and search")
        assertBounded(toolbar, inside: window, name: "Activity toolbar")
        let searchNode = try require(toolbar.descendants(matching: .any)["updates-search"], "Activity search")
        let searchField = searchNode.elementType == .textField
            ? searchNode
            : try require(searchNode.descendants(matching: .textField).firstMatch, "Activity search input")
        searchField.click()
        searchField.typeText("DESK-184")
        XCTAssertTrue(app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "DESK-184")).firstMatch.exists,
                      "Activity search should retain matching cached events")
        XCTAssertFalse(app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "DESK-176")).firstMatch.exists,
                       "Activity search should exclude non-matching cached events")
        searchField.click()
        searchField.typeKey("a", modifierFlags: .command)
        searchField.typeKey(.delete, modifierFlags: [])
        let unread = try require(app.buttons["updates-filter-unread"], "Unread activity filter")
        let all = try require(app.buttons["updates-filter-all"], "All activity filter")
        XCTAssertTrue(unread.isSelected, "Unread is the initial Activity filter")
        all.click()
        XCTAssertTrue(all.isSelected)
        let inProgress = try require(app.buttons["updates-status-in-progress"], "In progress status filter")
        inProgress.click()
        XCTAssertTrue(inProgress.isSelected, "Activity should expose selected status filters")
        let allStatuses = try require(app.buttons["updates-status-all"], "All statuses filter")
        allStatuses.click()
        XCTAssertTrue(allStatuses.isSelected, "All statuses should restore activity across status categories")
        unread.click()
        XCTAssertTrue(unread.isSelected)

        let activityRow = try require(
            app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "DESK-184")).firstMatch,
            "DESK-184 activity group"
        )
        assertBounded(activityRow, inside: window, name: "DESK-184 activity group")
        activityRow.click()
        let reader = try require(app.groups["update-reading-pane"], "selected Activity issue reader")
        assertBounded(reader, inside: window, name: "Activity reader")
        XCTAssertGreaterThan(reader.descendants(matching: .staticText).count, 2,
                             "selected issue and event timeline should expose readable history")
        XCTAssertTrue(reader.staticTexts["DESK-184"].exists || reader.label.contains("DESK-184"),
                      "reader should identify the selected issue")
        let timeline = try require(reader.descendants(matching: .any)["update-timeline"], "selected issue event timeline")
        assertBounded(timeline, inside: window, name: "Activity event timeline")
        XCTAssertGreaterThan(timeline.descendants(matching: .staticText).count, 0,
                             "timeline should expose at least one cached event")
        attachWindowScreenshot(named: "activity-desktop", window: window)
        let markRead = try require(app.buttons["update-pane-mark-read"], "Mark selected activity read")
        markRead.click()
        XCTAssertTrue(waitForLabel(of: unread, containing: "2"),
                      "marking the selected issue read should decrement the unread ticket count")
        all.click()
        let markAllRead = try require(app.buttons["updates-mark-all-read"], "Mark all activity read")
        markAllRead.click()
        XCTAssertTrue(unread.waitForExistence(timeout: 3))
        XCTAssertTrue(unread.label.contains("0"), "the fixture feed should report zero unread tickets")
        activityRow.click()
        XCTAssertTrue(reader.waitForExistence(timeout: 3), "read activity remains available in All")

        team.click()
        XCTAssertTrue(team.isSelected)
        let table = try require(app.descendants(matching: .any)["team-ticket-table"], "native Team tickets table")
        assertBounded(table, inside: window, name: "Team tickets table")
        let ageHeader = try require(app.buttons["sort:age"], "sortable Age column header")
        XCTAssertTrue(table.frame.contains(ageHeader.frame), "Age header should remain visible inside the Team table")
        let newestFirst = try require(table.staticTexts["DESK-184"], "DESK-184 team table row")
        let oldestPosition = try require(table.staticTexts["DESK-171"], "DESK-171 team table row")
        XCTAssertLessThan(oldestPosition.frame.minY, newestFirst.frame.minY,
                          "default Age descending should place the older team ticket first")
        assertBounded(ageHeader, inside: window, name: "Age sort header")
        clickCenter(of: ageHeader, in: window)
        XCTAssertTrue(waitForY(of: newestFirst, lessThan: oldestPosition.frame.minY),
                      "switching Age to ascending should reverse the native table row order")
        let selectedTeamRow = try require(table.staticTexts["DESK-184"], "sorted DESK-184 team row")
        XCTAssertTrue(table.frame.contains(selectedTeamRow.frame), "sorted Team row should remain visible inside the table")
        assertBounded(selectedTeamRow, inside: window, name: "selected Team table row")
        clickCenter(of: selectedTeamRow, in: window)
        let detail = try require(app.groups["team-issue-detail"], "read-only Team issue detail")
        assertBounded(detail, inside: window, name: "Team issue detail")
        XCTAssertTrue(detail.staticTexts["DESK-184"].exists || detail.label.contains("DESK-184"),
                      "selecting a different table row should update the Team detail")
        let teamStatus = try require(detail.descendants(matching: .any)["team-status-badge"], "Team detail In Progress status")
        XCTAssertTrue(teamStatus.label == "In Progress" || (teamStatus.value as? String) == "In Progress",
                      "Team detail should expose the current issue status")
        assertBounded(teamStatus, inside: window, name: "Team detail In Progress status")
        XCTAssertTrue(app.buttons["team-open-in-issues"].exists, "Team detail should offer navigation to Issues")
        attachWindowScreenshot(named: "team-desktop", window: window)
        app.buttons["team-open-in-issues"].click()
        XCTAssertTrue(waitForSelected(try require(app.buttons["nav-issues"], "Issues navigation"), timeout: 3),
                      "Open in Issues should navigate to the selected issue workspace")
    }

    func testNshCompactActivityTeamFixture() throws {
        try launchNshFixture(scenario: "workspace-compact")
        let window = try require(app.windows.firstMatch, "compact Activity and Team fixture window")
        XCTAssertLessThanOrEqual(window.frame.width, 800, "fixture must use a compact native window")
        let activity = try require(app.buttons["nav-updates"], "compact Activity navigation")
        let team = try require(app.buttons["nav-team"], "compact Team navigation")

        activity.click()
        XCTAssertTrue(activity.isSelected)
        let toolbar = try require(app.groups["updates-toolbar"], "compact Activity filters and search")
        assertBounded(toolbar, inside: window, name: "compact Activity toolbar")
        let activityRow = try require(
            app.buttons.matching(NSPredicate(format: "label CONTAINS %@", "DESK-184")).firstMatch,
            "compact DESK-184 activity group"
        )
        activityRow.click()
        let reader = try require(app.groups["update-reading-pane"], "compact Activity reader")
        let statusBadge = try require(reader.descendants(matching: .any)["activity-status-badge"], "compact Activity In Progress status")
        XCTAssertTrue(statusBadge.label == "In Progress" || (statusBadge.value as? String) == "In Progress",
                      "compact Activity should expose the current issue status")
        assertBounded(statusBadge, inside: window, name: "compact Activity In Progress status")
        XCTAssertTrue(reader.waitForExistence(timeout: 3))
        let activityBack = try require(app.buttons["update-reading-back"], "compact Activity Back")
        assertCompactBack(activityBack, inside: window, name: "compact Activity Back",
                          accessibleName: "Back to activity")
        XCTAssertFalse(app.descendants(matching: .any)["updates-reading-divider"].exists,
                       "compact Activity should use a single pane")
        attachWindowScreenshot(named: "activity-compact", window: window)
        activityBack.click()
        XCTAssertTrue(activityRow.waitForExistence(timeout: 3), "Back should restore the Activity list")
        XCTAssertTrue(toolbar.waitForExistence(timeout: 3), "Back should restore Activity filters")

        team.click()
        XCTAssertTrue(team.isSelected)
        let teamList = try require(app.descendants(matching: .any)["team-compact-list"], "compact Team ticket list")
        assertBounded(teamList, inside: window, name: "compact Team ticket list")
        let ticket = try require(
            app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "DESK-184")).firstMatch,
            "compact DESK-184 team ticket"
        )
        assertBounded(ticket, inside: window, name: "compact Team ticket")
        XCTAssertTrue(teamList.frame.contains(ticket.frame),
                      "the compact Team ticket should remain inside its list viewport")
        clickCenter(of: ticket, in: window)
        let detail = try require(app.groups["team-issue-detail"], "compact read-only Team detail")
        assertBounded(detail, inside: window, name: "compact Team detail")
        let teamStatus = try require(detail.descendants(matching: .any)["team-status-badge"], "compact Team In Progress status")
        XCTAssertTrue(teamStatus.label == "In Progress" || (teamStatus.value as? String) == "In Progress",
                      "compact Team detail should expose the current issue status")
        assertBounded(teamStatus, inside: window, name: "compact Team In Progress status")
        let detailIssueKey = try require(
            detail.staticTexts.matching(NSPredicate(format: "label == %@ OR value == %@", "DESK-184", "DESK-184"))
                .firstMatch,
            "compact Team detail issue identity"
        )
        assertBounded(detailIssueKey, inside: window, name: "compact Team detail issue identity")
        attachWindowScreenshot(named: "team-compact", window: window)
        let teamBack = try require(app.buttons["team-detail-back"], "compact Team Back")
        assertCompactBack(teamBack, inside: window, name: "compact Team Back",
                          accessibleName: "Back to team tickets")
        teamBack.click()
        XCTAssertTrue(teamList.waitForExistence(timeout: 3), "Back should restore the compact Team ticket list")
        XCTAssertTrue(ticket.waitForExistence(timeout: 3), "Back should retain the selected fixture row")
    }

    func testNshCompactActivityMarkReadFixture() throws {
        try launchNshFixture(scenario: "workspace-compact")
        let window = try require(app.windows.firstMatch, "compact Activity mark-read fixture window")
        XCTAssertLessThanOrEqual(window.frame.width, 800, "fixture must use a compact native window")
        let activity = try require(app.buttons["nav-updates"], "compact Activity navigation")
        activity.click()
        XCTAssertTrue(activity.isSelected, "Activity should be selected before marking a row read")
        let toolbar = try require(app.groups["updates-toolbar"], "compact Activity filters and search")
        assertBounded(toolbar, inside: window, name: "compact Activity toolbar")
        try verifyCompactMarkActivityRead(in: window)
    }

    private func verifyCompactCommentOptions(in window: XCUIElement) throws {
        let comments = try require(app.buttons["issue-comments-toggle"], "Comments disclosure")
        let attachments = try require(app.buttons["issue-attachments-toggle"], "Attachments disclosure")
        var scrollAttempts = 0
        while attachments.frame.maxY > window.frame.maxY && scrollAttempts < 5 {
            window.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.65))
                .scroll(byDeltaX: 0, deltaY: -120)
            scrollAttempts += 1
        }
        assertBounded(comments, inside: window, name: "Comments disclosure")
        assertBounded(attachments, inside: window, name: "Attachments disclosure")
        XCTAssertTrue(comments.label.hasPrefix("Comments,"), "Comments disclosure should expose its state")
        attachWindowScreenshot(named: "comments-disclosure-initial", window: window)
        comments.click()
        XCTAssertTrue(comments.waitForExistence(timeout: 3), "Comments disclosure should remain available after toggling")
        assertBounded(comments, inside: window, name: "collapsed Comments disclosure")
        attachWindowScreenshot(named: "comments-disclosure-collapsed", window: window)

        let options = try require(app.buttons["issue-comment-options-toggle"], "Comment options disclosure")
        assertBounded(options, inside: window, name: "Comment options disclosure")
        options.click()
        let menu = try require(app.descendants(matching: .any)["issue-comment-options-menu"], "Comment options menu")
        assertBounded(menu, inside: window, name: "Comment options menu")
        let writeComment = try require(menu.buttons["Write comment"], "Write comment menu action")
        XCTAssertFalse(writeComment.isEnabled, "fixture without a live workspace must not enable comment writing")
        let viewComments = try require(menu.buttons["View comments"], "View comments menu action")
        assertBounded(viewComments, inside: window, name: "View comments menu action")
        assertBounded(writeComment, inside: window, name: "disabled Write comment menu action")
        XCTAssertLessThan(viewComments.frame.minY, writeComment.frame.minY,
                          "compact menu actions should remain in their intended vertical order")
        attachWindowScreenshot(named: "comment-options-menu-open", window: window)

        options.click()
        XCTAssertTrue(menu.waitForNonExistence(timeout: 3), "the options disclosure should dismiss its menu")
        options.click()
        XCTAssertTrue(menu.waitForExistence(timeout: 3), "the options disclosure should reopen its menu")
        let reopenedViewComments = try require(menu.buttons["View comments"], "reopened View comments action")
        assertBounded(reopenedViewComments, inside: window, name: "reopened View comments action")
        clickCenter(of: reopenedViewComments, in: window)
        XCTAssertTrue(menu.waitForNonExistence(timeout: 3), "choosing View comments should dismiss the menu")
        options.click()
        XCTAssertTrue(menu.waitForExistence(timeout: 3), "menu should reopen to expose the routed section state")
        XCTAssertTrue(menu.buttons["Hide comments and attachments"].exists,
                      "View comments should expand the comments section and route to its hide action")
        assertBounded(comments, inside: window, name: "Comments disclosure after menu routing")
        attachWindowScreenshot(named: "comment-options-view-comments", window: window)
        options.click()
        XCTAssertTrue(menu.waitForNonExistence(timeout: 3), "the options disclosure should close after routing is verified")
    }

    private func verifyCompactMarkActivityRead(in window: XCUIElement) throws {
        let unread = try require(app.buttons["updates-filter-unread"], "Unread activity filter")
        let all = try require(app.buttons["updates-filter-all"], "All activity filter")
        XCTAssertTrue(unread.isSelected, "Unread should be the initial activity filter")
        let initialWidth = unread.frame.width
        assertBounded(unread, inside: window, name: "Unread activity filter")

        let groups = app.groups.matching(identifier: "update-group")
        let selectedGroup = try require(
            groups.matching(NSPredicate(format: "label CONTAINS %@", "DESK-184")).firstMatch,
            "unread DESK-184 activity group"
        )
        let otherGroup = try require(
            groups.matching(NSPredicate(format: "label CONTAINS %@", "DESK-179")).firstMatch,
            "other unread activity group"
        )
        let selectedMarkRead = try require(selectedGroup.buttons["update-mark-read"], "DESK-184 mark-read action")
        XCTAssertTrue(otherGroup.buttons["update-mark-read"].exists, "the other unread group should retain its own action")
        selectedMarkRead.click()

        let unreadCountUpdated = waitForLabel(of: unread, containing: "Unread · 2")
            || app.staticTexts["Unread · 2"].waitForExistence(timeout: 3)
        XCTAssertTrue(unreadCountUpdated, "marking one row read should decrement the unread ticket count by one")
        XCTAssertTrue(unread.isSelected, "mark-read should leave the Unread filter selected")
        XCTAssertFalse(groups.matching(NSPredicate(format: "label CONTAINS %@", "DESK-184")).firstMatch.exists,
                      "the read DESK-184 group should leave the Unread view")
        XCTAssertTrue(groups.matching(NSPredicate(format: "label CONTAINS %@", "DESK-179")).firstMatch.exists,
                       "marking one row read should preserve other unread groups")
        XCTAssertTrue(waitForWidth(of: unread, within: 8, of: initialWidth), "the changing unread count should not shift filter width")
        assertBounded(unread, inside: window, name: "Unread filter after marking one row read")
        attachWindowScreenshot(named: "activity-unread-after-single-mark-read", window: window)

        all.click()
        XCTAssertTrue(all.isSelected, "All should expose the complete activity feed")
        let readGroup = try require(
            groups.matching(NSPredicate(format: "label CONTAINS %@", "DESK-184")).firstMatch,
            "read DESK-184 activity group in All"
        )
        XCTAssertTrue(readGroup.exists, "the marked-read fixture group should remain available under All")
        XCTAssertFalse(readGroup.buttons["update-mark-read"].exists, "a read group should no longer offer Mark read")
        assertBounded(readGroup, inside: window, name: "read DESK-184 group under All")
        attachWindowScreenshot(named: "activity-all-after-single-mark-read", window: window)
    }

    private func launchNshFixture(scenario: String, data: String? = nil) throws {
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
        if let data {
            app.launchArguments.append("--fixture-data=\(data)")
        }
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

    private func clickCenter(of element: XCUIElement, in window: XCUIElement) {
        window.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0))
            .withOffset(CGVector(dx: element.frame.midX - window.frame.minX,
                                 dy: element.frame.midY - window.frame.minY))
            .click()
    }

    private func assertCompactBack(
        _ element: XCUIElement,
        inside window: XCUIElement,
        name: String,
        accessibleName: String
    ) {
        assertBounded(element, inside: window, name: name)
        XCTAssertEqual(element.label, accessibleName, "\(name) should preserve its semantic accessible name")
        XCTAssertGreaterThanOrEqual(element.frame.height, 43.5,
                                     "\(name) should provide at least a 44 point hit height")
    }

    private func assertFiniteBounded(_ frame: CGRect, name: String) {
        XCTAssertTrue(frame.minX.isFinite && frame.maxX.isFinite && frame.minY.isFinite && frame.maxY.isFinite,
                      "\(name) frame should remain finite")
        XCTAssertGreaterThan(frame.width, 0, "\(name) should have visible width")
        XCTAssertGreaterThan(frame.height, 0, "\(name) should have visible height")
        XCTAssertLessThan(frame.width, 2_000, "\(name) width should remain bounded")
        XCTAssertLessThan(frame.height, 1_000, "\(name) height should remain bounded")
    }

    private func attachWindowScreenshot(named name: String, window: XCUIElement, activateApp: Bool = false) {
        if activateApp {
            app.activate()
            guard app.wait(for: .runningForeground, timeout: 5), window.exists else {
                XCTFail("The fixture app must be foregrounded with its window present before capture")
                return
            }
        }
        let screenshot = XCTAttachment(screenshot: window.screenshot())
        screenshot.name = name
        screenshot.lifetime = .keepAlways
        add(screenshot)
    }

    private func waitForY(of element: XCUIElement, lessThan threshold: CGFloat) -> Bool {
        let expectation = XCTNSPredicateExpectation(
            predicate: NSPredicate { object, _ in
                guard let element = object as? XCUIElement else { return false }
                return element.frame.minY < threshold
            },
            object: element
        )
        return XCTWaiter.wait(for: [expectation], timeout: 3) == .completed
    }

    private func waitForLabel(of element: XCUIElement, containing value: String) -> Bool {
        let expectation = XCTNSPredicateExpectation(
            predicate: NSPredicate { object, _ in
                (object as? XCUIElement)?.label.contains(value) == true
            },
            object: element
        )
        return XCTWaiter.wait(for: [expectation], timeout: 3) == .completed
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
