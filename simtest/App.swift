import SwiftUI
import UIKit

let mode = ProcessInfo.processInfo.environment["MODE"] ?? "none"
func out(_ s: String) { print(s); fflush(stdout) }

@MainActor final class UI: ObservableObject {
    static let shared = UI()
    @Published var immersive = false
    @Published var path: [String] = []
}
final class FakePlayer: UIViewController {
    override var prefersStatusBarHidden: Bool { true }
    override func viewDidLoad() { super.viewDidLoad(); view.backgroundColor = .black }
    override func viewDidAppear(_ a: Bool) { super.viewDidAppear(a); UI.shared.immersive = true; Root.refresh(self) }
    override func viewWillDisappear(_ a: Bool) { UI.shared.immersive = false; super.viewWillDisappear(a); Root.refresh(self) }
}
final class PlayerContainer: UIViewController {
    let content = FakePlayer()
    override var childForStatusBarHidden: UIViewController? { content }
    override func viewDidLoad() {
        super.viewDidLoad(); addChild(content); view.addSubview(content.view)
        content.view.frame = view.bounds; content.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        content.didMove(toParent: self)
    }
}
final class Root: UIViewController {
    static func refresh(_ c: UIViewController) { var x: UIViewController? = c; while let y = x { y.setNeedsStatusBarAppearanceUpdate(); x = y.parent } }
    static func containsPlayer(_ c: UIViewController) -> Bool { c is PlayerContainer || c.children.contains { containsPlayer($0) } }
    override var prefersStatusBarHidden: Bool { UI.shared.immersive }
    override func viewDidLoad() { super.viewDidLoad(); view.backgroundColor = .systemYellow }
    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        Root.refresh(self)
        guard let t = transitionCoordinator, let bar = navigationController?.navigationBar,
              let from = t.viewController(forKey: .from), let to = t.viewController(forKey: .to),
              Self.containsPlayer(from), !Self.containsPlayer(to) else { return }
        out("trigger \(mode)")
        Meter.shared.start(bar)
        if mode == "alpha" {
            UIView.performWithoutAnimation { bar.alpha = 0 }
            t.animate(alongsideTransition: nil) { _ in DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { UIView.animate(withDuration: 0.15) { bar.alpha = 1 } } }
        }
        if mode.hasPrefix("mask") { PlayerExitBarCover.cover(bar, during: t) }
    }
}
@MainActor final class Meter: NSObject {
    static let shared = Meter()
    var bar: UINavigationBar!; var t0 = 0.0; var link: CADisplayLink?; var last = ""
    func start(_ b: UINavigationBar) { bar = b; t0 = CACurrentMediaTime(); link = CADisplayLink(target: self, selector: #selector(tick)); link!.add(to: .main, forMode: .common) }
    @objc func tick() {
        let l = bar.layer.presentation() ?? bar.layer
        let m = bar.layer.mask.map { String(format: "%.2f", ($0.presentation() ?? $0).opacity) } ?? "-"
        let s = String(format: "y=%.1f alpha=%.2f mask=%@ safeTop=%.0f", l.frame.minY, l.opacity, m, bar.window?.safeAreaInsets.top ?? -1)
        if s != last { out(String(format: "%4.0fms ", (CACurrentMediaTime() - t0) * 1000) + s); last = s }
    }
}
struct Host<T: UIViewController>: UIViewControllerRepresentable {
    let make: () -> T
    func makeUIViewController(context: Context) -> T { make() }
    func updateUIViewController(_ c: T, context: Context) {}
}
struct Page: View {
    let name: String
    var body: some View {
        Group { if name == "player" { Host { PlayerContainer() } } else { Host { Root() } } }
            .ignoresSafeArea()
            .navigationTitle("").navigationBarTitleDisplayMode(.inline)
            .toolbarRole(name == "stream" ? .editor : .automatic)
            .toolbar { ToolbarItem(placement: .principal) { Color.clear.frame(width: 1, height: 1) } }
            .toolbar(name == "player" ? .hidden : .visible, for: .navigationBar)
            .toolbarBackground(.hidden, for: .navigationBar)
    }
}
struct Content: View {
    @ObservedObject var ui = UI.shared
    var body: some View {
        NavigationStack(path: $ui.path) {
            Host { Root() }.ignoresSafeArea().navigationBarHidden(true)
                .navigationDestination(for: String.self) { Page(name: $0) }
        }
        .persistentSystemOverlays(ui.immersive ? .hidden : .automatic)
        .statusBarHidden(ui.immersive)
        .task {
            func wait(_ s: Double) async { try? await Task.sleep(nanoseconds: UInt64(s * 1e9)) }
            await wait(2); ui.path = ["stream"]; await wait(2); ui.path = ["stream", "player"]; await wait(3)
            out("pop"); ui.path = ["stream"]; await wait(3)
            if let w = (UIApplication.shared.connectedScenes.first as? UIWindowScene)?.windows.first { out("end safeTop=\(w.safeAreaInsets.top) size=\(w.bounds.size)") }
            exit(0)
        }
    }
}
@main struct TestApp: App { var body: some Scene { WindowGroup { Content() } } }
