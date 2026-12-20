import Foundation
import LanrollShared
import Security

/// Talks to the NAS: TLS 1.3 only, the NAS key checked against the pinned
/// fingerprint, and the connection key's certificate presented when paired.
final class PinnedTransport: NSObject, Transport, URLSessionDelegate {
    private let base: String
    private let fingerprint: Fingerprint
    private let identity: () -> SecIdentity?
    private var session: URLSession!

    /// - Parameter protocolClasses: for tests only (stub the network).
    init(
        address: NasAddress, fingerprint: Fingerprint, identity: @escaping () -> SecIdentity?,
        protocolClasses: [AnyClass]? = nil
    ) {
        base = "https://\(address.description())"
        self.fingerprint = fingerprint
        self.identity = identity
        super.init()
        let config = URLSessionConfiguration.ephemeral
        config.tlsMinimumSupportedProtocolVersion = .TLSv13
        config.tlsMaximumSupportedProtocolVersion = .TLSv13
        config.timeoutIntervalForRequest = 60
        config.urlCache = nil
        config.httpCookieStorage = nil
        if let protocolClasses { config.protocolClasses = protocolClasses }
        session = URLSession(configuration: config, delegate: self, delegateQueue: nil)
    }

    deinit { session.invalidateAndCancel() }

    func send(request: HttpRequest, completionHandler: @escaping (HttpResponse?, (any Error)?) -> Void) {
        guard request.path.hasPrefix("/"), let url = URL(string: base + request.path) else {
            completionHandler(HttpResponse.companion.failed(reason: "bad request path"), nil)
            return
        }
        var r = URLRequest(url: url)
        r.httpMethod = request.method
        for (name, value) in request.headers { r.setValue(value, forHTTPHeaderField: name) }
        if let body = request.body { r.httpBody = Data(kotlin: body) }
        session.dataTask(with: r) { data, response, error in
            completionHandler(Self.convert(data: data, response: response, error: error), nil)
        }.resume()
    }

    static func convert(data: Data?, response: URLResponse?, error: Error?) -> HttpResponse {
        if let error { return HttpResponse.companion.failed(reason: error.localizedDescription) }
        guard let http = response as? HTTPURLResponse else {
            return HttpResponse.companion.failed(reason: "no response")
        }
        var headers: [String: String] = [:]
        for (name, value) in http.allHeaderFields {
            headers["\(name)".lowercased()] = "\(value)"
        }
        return HttpResponse(status: Int32(http.statusCode), headers: headers, body: (data ?? Data()).kotlin, networkError: nil)
    }

    /// What to answer to a TLS challenge. Separate from the delegate method so it can be tested.
    func answer(method: String, trust: SecTrust?) -> (URLSession.AuthChallengeDisposition, URLCredential?) {
        switch method {
        case NSURLAuthenticationMethodServerTrust:
            if let trust, Pin.matches(trust: trust, fingerprint) { return (.useCredential, URLCredential(trust: trust)) }
            return (.cancelAuthenticationChallenge, nil)
        case NSURLAuthenticationMethodClientCertificate:
            // Not paired yet (pairing and recovery): connect without a certificate.
            guard let id = identity() else { return (.performDefaultHandling, nil) }
            return (.useCredential, URLCredential(identity: id, certificates: nil, persistence: .forSession))
        default:
            return (.cancelAuthenticationChallenge, nil)
        }
    }

    func urlSession(
        _ session: URLSession, didReceive challenge: URLAuthenticationChallenge,
        completionHandler: @escaping (URLSession.AuthChallengeDisposition, URLCredential?) -> Void
    ) {
        let (disposition, credential) = answer(
            method: challenge.protectionSpace.authenticationMethod, trust: challenge.protectionSpace.serverTrust)
        completionHandler(disposition, credential)
    }
}
