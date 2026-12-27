import UIKit

/// Keeps a page's navigation bar out of sight while the player closes on top of it.
///
/// The status bar is still hidden when the player starts closing, so iOS lays the page's back button
/// out too high and drops it into place at the end. iOS also drives the bar's own alpha during the
/// change, so the bar is covered with a mask, which iOS leaves alone, until it has stopped moving.
@MainActor
final class PlayerExitBarCover: NSObject {
    private static var current: PlayerExitBarCover?

    private let bar: UINavigationBar
    private let mask = CALayer()
    private let startedAt = CACurrentMediaTime()
    private var link: CADisplayLink?
    private var transitionEnded = false
    private var lastY = CGFloat.nan
    private var steadySince = CACurrentMediaTime()
    private var steadyFrames = 0

    private static let steadyTime = 0.12
    private static let steadyFrameCount = 6
    /// Never leaves the page without its back button.
    private static let longest = 1.5

    static func cover(_ bar: UINavigationBar, during transition: UIViewControllerTransitionCoordinator) {
        current?.remove()
        let cover = PlayerExitBarCover(bar)
        current = cover
        cover.start()
        transition.animate(alongsideTransition: nil) { _ in cover.endTransition() }
    }

    private init(_ bar: UINavigationBar) {
        self.bar = bar
    }

    private func start() {
        mask.frame = CGRect(x: -4000, y: -4000, width: 12000, height: 12000)
        mask.backgroundColor = UIColor.black.cgColor
        mask.opacity = 0
        bar.layer.mask = mask
        let link = CADisplayLink(target: self, selector: #selector(tick))
        link.add(to: .main, forMode: .common)
        self.link = link
    }

    /// The bar drops into place just after this, so only stillness from here on counts.
    private func endTransition() {
        transitionEnded = true
        steadySince = CACurrentMediaTime()
        steadyFrames = 0
    }

    @objc private func tick() {
        let now = CACurrentMediaTime()
        let y = (bar.layer.presentation() ?? bar.layer).frame.minY
        if y != lastY {
            lastY = y
            steadySince = now
            steadyFrames = 0
        } else {
            steadyFrames += 1
        }
        let settled = transitionEnded
            && steadyFrames >= Self.steadyFrameCount
            && now - steadySince >= Self.steadyTime
        if settled || now - startedAt >= Self.longest { reveal() }
    }

    private func reveal() {
        link?.invalidate()
        link = nil
        CATransaction.begin()
        CATransaction.setAnimationDuration(0.15)
        CATransaction.setCompletionBlock { [self] in remove() }
        mask.opacity = 1
        CATransaction.commit()
    }

    private func remove() {
        link?.invalidate()
        link = nil
        if bar.layer.mask === mask { bar.layer.mask = nil }
        if Self.current === self { Self.current = nil }
    }
}
