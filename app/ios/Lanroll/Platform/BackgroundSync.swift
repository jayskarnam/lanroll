import BackgroundTasks
import Foundation

/// Lets iOS run a sync in the background, usually within minutes of the phone
/// being on Wi-Fi and charging. iOS decides when (docs/MOBILE.md).
enum BackgroundSync {
    static let taskId = "io.github.jayskarnam.lanroll.sync"

    @MainActor
    static func register(_ model: AppModel) {
        BGTaskScheduler.shared.register(forTaskWithIdentifier: taskId, using: nil) { task in
            schedule()
            let work = Task { @MainActor in
                await model.sync()
                task.setTaskCompleted(success: true)
            }
            task.expirationHandler = {
                Task { @MainActor in model.stopSync() }
                work.cancel()
            }
        }
    }

    static func schedule() {
        let request = BGProcessingTaskRequest(identifier: taskId)
        request.requiresNetworkConnectivity = true
        request.earliestBeginDate = Date(timeIntervalSinceNow: 15 * 60)
        try? BGTaskScheduler.shared.submit(request)
    }
}
