import Network
import UIKit

/// What the owner of the phone wants for torrents to run, as the engine reports it.
struct PhoneRules: Decodable, Equatable {
    var wifiOnly = false
    var chargingOnly = false
    var batterySaver = false
    var vpnOnly = false

    static let lowBattery: Float = 0.2

    /// Why nothing may run with the phone like this, or an empty text.
    func reason(_ phone: PhoneState) -> String {
        if vpnOnly && !phone.vpn { return "vpn" }
        if wifiOnly && !phone.wifi { return "wifi" }
        if phone.charging { return "" }
        if chargingOnly { return "charging" }
        return batterySaver && phone.battery >= 0 && phone.battery < Self.lowBattery ? "battery" : ""
    }

    /// For while the app is asleep: nobody can judge then, so nothing with a rule may move
    /// when it wakes up, until the phone has been looked at again.
    var reasonAsleep: String {
        vpnOnly ? "vpn" : wifiOnly ? "wifi" : chargingOnly ? "charging" : batterySaver ? "battery" : ""
    }
}

struct PhoneState: Equatable {
    /// Everything goes through a VPN.
    var vpn = false
    /// Connected by Wi-Fi or a cable, also underneath a VPN.
    var wifi = false
    var charging = false
    /// From 0 to 1, or below 0 if unknown.
    var battery: Float = -1

    /// iOS has no question for this. But whatever it uses first is where the connections go,
    /// and VPNs have their own kinds of name there.
    static func isVPN(_ interface: String?) -> Bool {
        ["utun", "ipsec", "ppp", "tun", "tap"].contains { interface?.hasPrefix($0) == true }
    }
}

/// Watches the phone, and says when something about it changed.
final class Phone {
    private let paths = NWPathMonitor()
    private let wifi = NWPathMonitor(requiredInterfaceType: .wifi)

    init(changed: @escaping () -> Void) {
        for monitor in [paths, wifi] {
            monitor.pathUpdateHandler = { _ in changed() }
            monitor.start(queue: .main)
        }
        UIDevice.current.isBatteryMonitoringEnabled = true
        for name in [UIDevice.batteryStateDidChangeNotification, UIDevice.batteryLevelDidChangeNotification] {
            NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { _ in changed() }
        }
    }

    var state: PhoneState {
        let path = paths.currentPath
        let vpn = path.status == .satisfied && PhoneState.isVPN(path.availableInterfaces.first?.name)
        let direct = path.status == .satisfied && !path.usesInterfaceType(.cellular) && (path.usesInterfaceType(.wifi) || path.usesInterfaceType(.wiredEthernet))
        // iPhones prefer Wi-Fi whenever it works, so that is what the VPN uses.
        let underneath = vpn && !path.usesInterfaceType(.cellular) && wifi.currentPath.status == .satisfied
        let device = UIDevice.current
        return PhoneState(vpn: vpn, wifi: direct || underneath, charging: device.batteryState == .charging || device.batteryState == .full, battery: device.batteryLevel)
    }
}
