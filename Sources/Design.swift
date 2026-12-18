import SwiftUI

extension Color {
    init(hex: Int) {
        self.init(.sRGB, red: Double((hex >> 16) & 255)/255, green: Double((hex >> 8) & 255)/255,
                  blue: Double(hex & 255)/255, opacity: 1)
    }
    static let ink = Color(hex: 0x182924)
    static let quiet = Color(hex: 0x65746E)
    static let border = Color(hex: 0xDDE4E0)
    static let greenInk = Color(hex: 0x087957)
    static let brand = Color(hex: 0x0B8A62)
    static let wash = Color(hex: 0xECF9F2)
    static let rust = Color(hex: 0xA34B1D)
}

struct Logo: View {
    let platform: Platform
    var size: CGFloat = 26
    var body: some View {
        ZStack {
            switch platform {
            case .x:
                RoundedRectangle(cornerRadius: 6).fill(Color.black)
                Path { p in
                    p.move(to: CGPoint(x: 5, y: 5))
                    for (x,y) in [(11.8,5.0),(15.4,10.2),(19.9,5.0),(22.2,5.0),(16.5,11.8),(23.0,21.0),(16.2,21.0),(12.1,15.2),(7.2,21.0),(4.8,21.0),(11.0,13.6)] {
                        p.addLine(to: CGPoint(x: x, y: y))
                    }
                    p.closeSubpath()
                    p.move(to: CGPoint(x: 8.2, y: 6.7))
                    p.addLine(to: CGPoint(x: 11, y: 6.7))
                    p.addLine(to: CGPoint(x: 19.8, y: 19.4))
                    p.addLine(to: CGPoint(x: 17, y: 19.4))
                    p.closeSubpath()
                }.fill(.white, style: FillStyle(eoFill: true)).offset(x: -0.7)
            case .facebook:
                Circle().fill(Color(hex: 0x0866FF))
                Path { p in
                    p.move(to: .init(x: 11, y: 26))
                    p.addLine(to: .init(x: 11, y: 16))
                    p.addLine(to: .init(x: 8, y: 16))
                    p.addLine(to: .init(x: 8, y: 12))
                    p.addLine(to: .init(x: 11, y: 12))
                    p.addCurve(to: .init(x: 19, y: 5), control1: .init(x: 10.5, y: 5), control2: .init(x: 13, y: 4))
                    p.addLine(to: .init(x: 19, y: 8.4))
                    p.addCurve(to: .init(x: 15.3, y: 12), control1: .init(x: 15.1, y: 8), control2: .init(x: 15.3, y: 9))
                    p.addLine(to: .init(x: 19, y: 12))
                    p.addLine(to: .init(x: 18.3, y: 16))
                    p.addLine(to: .init(x: 15.3, y: 16))
                    p.addLine(to: .init(x: 15.3, y: 26))
                }.fill(.white)
            case .instagram:
                RoundedRectangle(cornerRadius: 7).fill(LinearGradient(colors: [Color(hex: 0x6539DC), Color(hex: 0xD92088), Color(hex: 0xFF4333), Color(hex: 0xFFBC37)], startPoint: .topTrailing, endPoint: .bottomLeading))
                RoundedRectangle(cornerRadius: 5.5).stroke(.white, lineWidth: 2).padding(4)
                Circle().stroke(.white, lineWidth: 2).padding(8.5)
                Circle().fill(.white).frame(width: 2.5, height: 2.5).offset(x: 5, y: -5)
            case .linkedin:
                RoundedRectangle(cornerRadius: 4).fill(Color(hex: 0x0A66C2))
                Text("in").font(.custom("HelveticaNeue-Bold", size: 23)).kerning(-0.8).foregroundStyle(.white).offset(y: -0.6)
            }
        }
        .frame(width: 26, height: 26).scaleEffect(size / 26)
        .frame(width: size, height: size).accessibilityLabel(platform.rawValue)
    }
}

struct AppMark: View {
    var body: some View {
        Image("fold").resizable().scaledToFit().frame(width: 46, height: 46)
            .padding(.horizontal, -6).accessibilityHidden(true)
    }
}

struct ActionStyle: ButtonStyle {
    var primary = false
    var compact = false
    @Environment(\.isEnabled) var enabled
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: compact ? 13 : 14, weight: .semibold))
            .foregroundStyle(primary ? Color.white : Color.ink)
            .padding(.horizontal, compact ? 13 : 19).frame(height: compact ? 34 : 44)
            .background(primary ? (enabled ? Color.brand : Color(hex: 0x82B8A5)) : Color.white, in: RoundedRectangle(cornerRadius: 10))
            .overlay(RoundedRectangle(cornerRadius: 10).stroke(primary ? Color.clear : .border))
            .contentShape(Rectangle()).opacity(configuration.isPressed ? 0.7 : 1)
    }
}

struct AirMail: View {
    var body: some View {
        Canvas { context, _ in
            func polygon(_ points: [(Double, Double)], _ color: Int) {
                var p = Path()
                p.addLines(points.map { .init(x: $0.0, y: $0.1) })
                p.closeSubpath()
                context.fill(p, with: .color(Color(hex: color)))
            }
            for (x,y,r) in [(83.0,51.0,41.0),(48,62,20),(126,62,24),(34,70,12),(148,72,10)] {
                context.fill(Path(ellipseIn: .init(x: x-r, y: y-r, width: r*2, height: r*2)), with: .color(Color(hex: 0xE5F7EE)))
            }
            var trail = Path()
            trail.move(to: .init(x: 5,y: 75))
            trail.addCurve(to: .init(x: 53,y: 69), control1: .init(x: 20,y: 89), control2: .init(x: 55,y: 88))
            trail.addCurve(to: .init(x: 42,y: 74), control1: .init(x: 53,y: 58), control2: .init(x: 39,y: 62))
            trail.addCurve(to: .init(x: 84,y: 65), control1: .init(x: 47,y: 93), control2: .init(x: 72,y: 79))
            context.stroke(trail, with: .color(Color(hex: 0x599D85)), style: StrokeStyle(lineWidth: 1.6, lineCap: .round, dash: [4,4]))
            polygon([(60,40),(136,13),(91,54)], 0x52CC9C)
            polygon([(82,49),(136,13),(89,70)], 0x087957)
            polygon([(89,70),(98,52),(105,59)], 0x004F41)
            polygon([(88,54),(136,13),(117,72)], 0x13AB78)
            for (x,y,s) in [(45.0,29.0,6.0),(143,45,4),(101,7,3)] {
                polygon([(x-s,y),(x-1,y-1),(x,y-s),(x+1,y-1),(x+s,y),(x+1,y+1),(x,y+s),(x-1,y+1)],0xEFA84C)
            }
        }.frame(width: 170, height: 98)
    }
}
