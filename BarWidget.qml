import QtQuick
import QtQuick.Layouts
import Quickshell.Io
import qs.Commons
import qs.Commons as Commons
import qs.Ui

BarWidget {
  id: root
  moduleName: "io.github.id8872.emwave"
  implicitWidth: button.implicitWidth
  implicitHeight: button.implicitHeight

  // Public properties (also inspectable via `omarchy agent look plugin --set ...`)
  property bool popupOpen: false
  property bool monitoring: false
  property bool sensorConnected: false
  property bool demoMode: false
  property bool borderEnabled: false
  property bool glowEnabled: false
  property int glowRange: 24
  property bool ledSync: true
  property int challengeLevel: 2

  property real bpm: 0
  property int ibiMs: 0
  property string coherenceZone: "idle" // "idle" | "red" | "blue" | "green"
  property real coherenceScore: 0
  property real achievementScore: 0

  readonly property string pluginDir: {
    var u = Qt.resolvedUrl(".").toString()
    if (u.indexOf("file://") === 0) u = u.slice(7)
    if (u.length > 1 && u.charAt(u.length - 1) === "/") u = u.slice(0, -1)
    return u
  }
  readonly property string cliBin: pluginDir + "/bin/emwave-cli"
  readonly property string guiBin: pluginDir + "/bin/emwave-gui"
  readonly property string hyprScript: pluginDir + "/hypr-feedback.sh"

  Translations { id: strings; directory: Qt.resolvedUrl("i18n") }

  function close() {
    popupOpen = false
  }

  function zoneColor(z) {
    if (z === "green") return "#3cd26e"
    if (z === "blue") return "#50a0ff"
    if (z === "red") return "#eb5555"
    return root.monitoring ? "#55b4d4" : Commons.Color.popups.text
  }

  function zoneLabel(z) {
    if (z === "green") return strings.t("zone.green")
    if (z === "blue") return strings.t("zone.blue")
    if (z === "red") return strings.t("zone.red")
    return strings.t("zone.idle")
  }

  function zoneDot(z) {
    if (z === "green" || z === "blue" || z === "red") return " ●"
    return ""
  }

  function buildCliArgs() {
    var args = [root.cliBin, "--json", "--level", String(root.challengeLevel)]
    if (!root.ledSync) args.push("--no-led")
    if (root.demoMode) args.push("--demo")
    return args
  }

  function syncHyprland() {
    if (!root.monitoring || (!root.borderEnabled && !root.glowEnabled)) {
      hyprProc.command = [root.hyprScript, "restore"]
      hyprProc.running = false
      hyprProc.running = true
      return
    }
    hyprProc.command = [
      root.hyprScript,
      "apply",
      root.coherenceZone,
      root.borderEnabled ? "1" : "0",
      root.glowEnabled ? "1" : "0",
      String(root.glowRange)
    ]
    hyprProc.running = false
    hyprProc.running = true
  }

  function saveConfig() {
    saveProc.command = [
      root.hyprScript,
      "save-config",
      root.monitoring ? "1" : "0",
      root.borderEnabled ? "1" : "0",
      root.glowEnabled ? "1" : "0",
      String(root.glowRange),
      root.ledSync ? "1" : "0",
      String(root.challengeLevel),
      root.demoMode ? "1" : "0"
    ]
    saveProc.running = false
    saveProc.running = true
  }

  function restartMonitorIfRunning() {
    if (!root.monitoring) return
    sensorProc.running = false
    sensorProc.command = root.buildCliArgs()
    sensorProc.running = true
  }

  function setMonitoring(on) {
    if (root.monitoring === on) return
    root.monitoring = on
    if (on) {
      root.bpm = 0
      root.ibiMs = 0
      root.coherenceZone = "idle"
      root.coherenceScore = 0
      root.achievementScore = 0
      sensorProc.command = root.buildCliArgs()
      sensorProc.running = true
      root.syncHyprland()
    } else {
      sensorProc.running = false
      root.sensorConnected = false
      root.coherenceZone = "idle"
      root.syncHyprland()
    }
    root.saveConfig()
  }

  Component.onCompleted: {
    loadProc.running = true
  }

  Component.onDestruction: {
    sensorProc.running = false
    if (root.bar) {
      root.bar.run(root.hyprScript + " restore")
    }
  }

  Process {
    id: loadProc
    command: [root.hyprScript, "load-config"]
    stdout: StdioCollector {
      waitForEnd: true
      onStreamFinished: {
        try {
          var cfg = JSON.parse(text || "{}")
          if (typeof cfg.borderEnabled === "boolean") root.borderEnabled = cfg.borderEnabled
          if (typeof cfg.glowEnabled === "boolean") root.glowEnabled = cfg.glowEnabled
          if (typeof cfg.glowRange === "number" && cfg.glowRange >= 8 && cfg.glowRange <= 40) {
            root.glowRange = Math.round(cfg.glowRange)
          }
          if (typeof cfg.ledSync === "boolean") root.ledSync = cfg.ledSync
          if (typeof cfg.challengeLevel === "number" && cfg.challengeLevel >= 1 && cfg.challengeLevel <= 4) {
            root.challengeLevel = Math.round(cfg.challengeLevel)
          }
          if (typeof cfg.demoMode === "boolean") root.demoMode = cfg.demoMode
          if (cfg.monitoring === true) {
            root.setMonitoring(true)
          }
        } catch (e) {
          // Use defaults on parse failure
        }
      }
    }
  }

  Process {
    id: saveProc
  }

  Process {
    id: hyprProc
  }

  Process {
    id: sensorProc
    running: false
    stdout: SplitParser {
      onRead: function(line) {
        if (!line || line.length > 512) return
        try {
          var msg = JSON.parse(line)
          if (msg.type === "status") {
            root.sensorConnected = !!msg.connected
          } else if (msg.type === "beat") {
            if (!msg.artifact && typeof msg.bpm === "number" && msg.bpm >= 30 && msg.bpm <= 220) {
              root.bpm = msg.bpm
            }
            if (typeof msg.ibi_ms === "number" && msg.ibi_ms > 0) {
              root.ibiMs = Math.round(msg.ibi_ms)
            }
          } else if (msg.type === "score") {
            if (msg.zone === "red" || msg.zone === "blue" || msg.zone === "green") {
              root.coherenceZone = msg.zone
            }
            if (typeof msg.score === "number") root.coherenceScore = msg.score
            if (typeof msg.achievement === "number") root.achievementScore = msg.achievement
            root.syncHyprland()
          }
        } catch (e) {
          // Ignore malformed lines
        }
      }
    }
  }

  WidgetButton {
    id: button
    anchors.fill: parent
    bar: root.bar
    active: root.monitoring && (root.coherenceZone === "red" || root.coherenceZone === "green")
    activeColor: root.coherenceZone === "green" ? "#3cd26e" : "#eb5555"
    text: {
      var icon = "\u{F02D5}"
      if (!root.monitoring) return icon
      if (root.bpm > 0) {
        return icon + " " + Commons.I18n.formatNumber(Math.round(root.bpm)) + root.zoneDot(root.coherenceZone)
      }
      return icon + " --"
    }
    tooltipText: {
      if (!root.monitoring) return strings.t("tooltip.idle")
      if (root.bpm > 0) {
        return strings.t("tooltip.running")
          .arg(Commons.I18n.formatNumber(Math.round(root.bpm)))
          .arg(root.zoneLabel(root.coherenceZone))
          .arg(Commons.I18n.formatNumber(root.coherenceScore, 2))
      }
      return strings.t("tooltip.waiting")
    }
    onPressed: function(mouseButton) {
      if (mouseButton === Qt.RightButton) {
        root.setMonitoring(!root.monitoring)
      } else {
        root.popupOpen = !root.popupOpen
      }
    }
  }

  PopupCard {
    id: popup
    anchorItem: root
    bar: root.bar
    owner: root
    open: root.popupOpen
    contentWidth: popup.fittedContentWidth(Style.space(310))
    contentHeight: popup.fittedContentHeight(column.implicitHeight)

    Column {
      id: column
      width: parent.width
      spacing: Style.space(8)

      // Header row: title + connection status
      RowLayout {
        width: parent.width
        spacing: Style.space(6)

        Text {
          textFormat: Text.PlainText
          text: strings.t("title")
          color: Commons.Color.popups.text
          font.family: Style.font.family
          font.pixelSize: Style.font.subtitle
          font.bold: true
          Layout.fillWidth: true
        }

        Text {
          textFormat: Text.PlainText
          text: {
            if (!root.monitoring) return strings.t("status.off")
            if (root.demoMode) return strings.t("status.demo")
            return root.sensorConnected ? strings.t("status.connected") : strings.t("status.connecting")
          }
          color: root.sensorConnected ? "#3cd26e" : Commons.Color.popups.text
          opacity: root.sensorConnected ? 1.0 : 0.7
          font.family: Style.font.family
          font.pixelSize: Style.font.caption
        }
      }

      // Live metrics summary row
      RowLayout {
        width: parent.width
        spacing: Style.space(10)

        Column {
          spacing: Style.space(2)
          Text {
            textFormat: Text.PlainText
            text: root.bpm > 0
              ? strings.t("metric.bpm").arg(Commons.I18n.formatNumber(Math.round(root.bpm)))
              : "-- BPM"
            color: Commons.Color.popups.text
            font.family: Style.font.family
            font.pixelSize: Style.font.title
            font.bold: true
          }
          Text {
            textFormat: Text.PlainText
            text: root.ibiMs > 0
              ? strings.t("metric.ibi").arg(Commons.I18n.formatNumber(root.ibiMs))
              : "IBI -- ms"
            color: Commons.Color.popups.text
            opacity: 0.75
            font.family: Style.font.family
            font.pixelSize: Style.font.caption
          }
        }

        Item { Layout.fillWidth: true }

        Column {
          spacing: Style.space(2)
          Text {
            textFormat: Text.PlainText
            text: root.zoneLabel(root.coherenceZone)
            color: root.zoneColor(root.coherenceZone)
            font.family: Style.font.family
            font.pixelSize: Style.font.subtitle
            font.bold: true
            anchors.right: parent.right
          }
          Text {
            textFormat: Text.PlainText
            text: strings.t("metric.coherence").arg(Commons.I18n.formatNumber(root.coherenceScore, 2))
              + "  |  "
              + strings.t("metric.achievement").arg(Commons.I18n.formatNumber(root.achievementScore, 0))
            color: Commons.Color.popups.text
            opacity: 0.75
            font.family: Style.font.family
            font.pixelSize: Style.font.caption
            anchors.right: parent.right
          }
        }
      }

      PanelSeparator { width: parent.width }

      // Configurable toggles
      Toggle {
        width: parent.width
        label: strings.t("toggle.monitor")
        description: strings.t("toggle.monitor.desc")
        checked: root.monitoring
        onClicked: root.setMonitoring(!root.monitoring)
      }

      Toggle {
        width: parent.width
        label: strings.t("toggle.border")
        description: strings.t("toggle.border.desc")
        checked: root.borderEnabled
        onClicked: {
          root.borderEnabled = !root.borderEnabled
          root.syncHyprland()
          root.saveConfig()
        }
      }

      Toggle {
        width: parent.width
        label: strings.t("toggle.glow")
        description: strings.t("toggle.glow.desc")
        checked: root.glowEnabled
        onClicked: {
          root.glowEnabled = !root.glowEnabled
          root.syncHyprland()
          root.saveConfig()
        }
      }

      // Glow intensity slider (shown when Hyprland Glow is enabled)
      Column {
        width: parent.width
        visible: root.glowEnabled
        spacing: Style.space(2)

        Text {
          textFormat: Text.PlainText
          text: strings.t("slider.glowRange").arg(Commons.I18n.formatNumber(root.glowRange))
          color: Commons.Color.popups.text
          opacity: 0.85
          font.family: Style.font.family
          font.pixelSize: Style.font.caption
        }

        PanelSlider {
          width: parent.width
          bar: root.bar
          minimum: 8
          maximum: 40
          step: 2
          integer: true
          value: root.glowRange
          onMoved: function(v) {
            root.glowRange = Math.round(v)
          }
          onReleased: function(v) {
            root.glowRange = Math.round(v)
            root.syncHyprland()
            root.saveConfig()
          }
        }
      }

      Toggle {
        width: parent.width
        label: strings.t("toggle.led")
        description: strings.t("toggle.led.desc")
        checked: root.ledSync
        onClicked: {
          root.ledSync = !root.ledSync
          root.restartMonitorIfRunning()
          root.saveConfig()
        }
      }

      Toggle {
        width: parent.width
        label: strings.t("toggle.demo")
        description: strings.t("toggle.demo.desc")
        checked: root.demoMode
        onClicked: {
          root.demoMode = !root.demoMode
          root.restartMonitorIfRunning()
          root.saveConfig()
        }
      }

      PanelSeparator { width: parent.width }

      // Challenge level buttons
      Text {
        textFormat: Text.PlainText
        text: strings.t("label.challenge")
        color: Commons.Color.popups.text
        opacity: 0.85
        font.family: Style.font.family
        font.pixelSize: Style.font.caption
      }

      RowLayout {
        width: parent.width
        spacing: Style.space(4)

        Repeater {
          model: [
            { lvl: 1, key: "level.1" },
            { lvl: 2, key: "level.2" },
            { lvl: 3, key: "level.3" },
            { lvl: 4, key: "level.4" }
          ]

          Button {
            Layout.fillWidth: true
            text: strings.t(modelData.key)
            bordered: true
            selected: root.challengeLevel === modelData.lvl
            onClicked: {
              root.challengeLevel = modelData.lvl
              root.restartMonitorIfRunning()
              root.saveConfig()
            }
          }
        }
      }

      Button {
        width: parent.width
        text: strings.t("action.openGui")
        bordered: true
        onClicked: {
          root.popupOpen = false
          if (root.bar) root.bar.run(root.guiBin)
        }
      }
    }
  }
}
