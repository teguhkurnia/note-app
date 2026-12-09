import UIKit

/// UIKit owns the window; GPUI renders the app inside one child view.
///
/// The split matters on iOS: the navigation bar, safe areas, and keyboard
/// avoidance stay native, and GPUI only supplies the content between them.
@main
final class AppDelegate: UIResponder, UIApplicationDelegate {
    var window: UIWindow?

    func application(
        _ application: UIApplication,
        didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]?
    ) -> Bool {
        let window = UIWindow(frame: UIScreen.main.bounds)
        window.rootViewController = NotesViewController()
        window.makeKeyAndVisible()
        self.window = window
        return true
    }

    func applicationDidBecomeActive(_ application: UIApplication) {
        gpui_ios_did_become_active(nil)
    }

    func applicationWillResignActive(_ application: UIApplication) {
        gpui_ios_will_resign_active(nil)
    }
}

/// A UIView that hosts the GPUI view built by the Rust shell.
///
/// The embedded GPUI view is created once and lives for the app's lifetime;
/// UIKit constrains it like any other subview.
final class GpuiView: UIView {
    private let gpuiWindow: UnsafeMutableRawPointer
    private let contentController: UIViewController

    override init(frame: CGRect) {
        // Tell the platform not to create a second native window, then start
        // the GPUI application whose root view `gpui_ios_register_app` installs.
        gpui_ios_set_embedded()
        gpui_ios_register_app()
        gpui_ios_run_demo()

        guard let window = gpui_ios_get_window(),
              let controller = gpui_ios_view_controller(window) else {
            fatalError("Could not create the GPUI view")
        }
        gpuiWindow = window
        contentController = Unmanaged<UIViewController>.fromOpaque(controller)
            .takeUnretainedValue()
        super.init(frame: frame)
        clipsToBounds = true
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is unsupported") }

    func attach(to parent: UIViewController) {
        parent.addChild(contentController)
        addSubview(contentController.view)
        contentController.didMove(toParent: parent)
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard bounds.width > 0, bounds.height > 0,
              contentController.view.frame != bounds else { return }
        // Publish geometry and the redraw together: without the transaction,
        // Core Animation stretches the previous drawable until the next tick.
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        contentController.view.frame = bounds
        gpui_ios_layout_view(gpuiWindow)
        drawFrame()
        CATransaction.commit()
    }

    func drawFrame() { _ = gpui_ios_request_frame(gpuiWindow) }
}

final class NotesViewController: UIViewController {
    private var gpui: GpuiView!
    private var displayLink: CADisplayLink?

    override func viewDidLoad() {
        super.viewDidLoad()
        title = "Notes"
        overrideUserInterfaceStyle = .light
        view.backgroundColor = .systemBackground

        gpui = GpuiView(frame: .zero)
        gpui.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(gpui)
        gpui.attach(to: self)

        NSLayoutConstraint.activate([
            gpui.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor),
            gpui.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            gpui.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            // Stop above the keyboard; GPUI does the scrolling inside.
            gpui.bottomAnchor.constraint(equalTo: view.keyboardLayoutGuide.topAnchor),
        ])
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        // GPUI draws on demand; this drives the frames.
        displayLink = CADisplayLink(target: self, selector: #selector(renderFrame))
        displayLink?.add(to: .main, forMode: .common)
    }

    override func viewWillDisappear(_ animated: Bool) {
        displayLink?.invalidate()
        displayLink = nil
        super.viewWillDisappear(animated)
    }

    @objc private func renderFrame() { gpui.drawFrame() }
}
