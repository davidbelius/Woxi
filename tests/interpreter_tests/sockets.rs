use super::*;

/// A bounded wait for a condition a socket handler makes true. Handlers run
/// on the evaluating thread, so `Pause` is what gives them their turn; the
/// loop keeps the tests from depending on how fast the machine is.
fn wait_until(condition: &str) -> String {
  format!("Do[If[{condition}, Break[]]; Pause[0.02], {{500}}];")
}

/// An echo server on a port the operating system picks, plus a client
/// connected to it. Leaves `srv`, `lis`, `port` and `c` bound.
fn echo_setup(handler: &str) -> String {
  format!(
    "srv = SocketOpen[0]; \
     port = srv[\"DestinationPort\"]; \
     lis = SocketListen[srv, {handler}]; \
     c = SocketConnect[port]; "
  )
}

mod sockets {
  use super::*;

  mod objects {
    use super::*;

    #[test]
    fn socket_open_returns_a_socket_object() {
      clear_state();
      let result = interpret("Head[SocketOpen[0]]").unwrap();
      assert_eq!(result, "SocketObject");
    }

    #[test]
    fn listening_socket_uuid_carries_the_tcpserver_prefix() {
      clear_state();
      let result =
        interpret("StringStartsQ[SocketOpen[0][\"UUID\"], \"TCPSERVER-\"]")
          .unwrap();
      assert_eq!(result, "True");
    }

    #[test]
    fn socket_object_prints_its_uuid_unquoted() {
      clear_state();
      // wolframscript shows `SocketObject[TCPSERVER-…]`, without the quotes
      // a plain string argument would otherwise print with.
      let result = interpret(
        "srv = SocketOpen[0]; \
         StringMatchQ[ToString[srv], \
           \"SocketObject[TCPSERVER-\" ~~ __ ~~ \"]\"]",
      )
      .unwrap();
      assert_eq!(result, "True");
    }

    #[test]
    fn socket_listener_is_an_integer_keyed_object() {
      clear_state();
      let result = interpret(
        "srv = SocketOpen[0]; lis = SocketListen[srv, Identity]; \
         {Head[lis], IntegerQ[First[lis]]}",
      )
      .unwrap();
      assert_eq!(result, "{SocketListener, True}");
    }

    #[test]
    fn port_zero_asks_the_system_for_a_free_port() {
      clear_state();
      let result = interpret("SocketOpen[0][\"DestinationPort\"] > 0").unwrap();
      assert_eq!(result, "True");
    }

    #[test]
    fn a_client_reports_the_port_it_connected_to() {
      clear_state();
      let result = interpret(
        "srv = SocketOpen[0]; port = srv[\"DestinationPort\"]; \
         SocketConnect[port][\"DestinationPort\"] == port",
      )
      .unwrap();
      assert_eq!(result, "True");
    }

    #[test]
    fn host_and_port_spellings_agree() {
      clear_state();
      // `SocketConnect` takes the endpoint as a `"host:port"` string and as
      // a `{host, port}` list; both reach the same server.
      let result = interpret(
        "srv = SocketOpen[0]; port = srv[\"DestinationPort\"]; \
         a = SocketConnect[\"127.0.0.1:\" <> ToString[port]]; \
         d = SocketConnect[{\"127.0.0.1\", port}]; \
         Union[Map[#[\"DestinationPort\"] &, {a, d}]] === {port}",
      )
      .unwrap();
      assert_eq!(result, "True");
    }

    // The second argument is the *protocol*, not a port — so the host/port
    // pair has to be written as a list. `"ZMQ"` alone is a ZeroMQ PAIR
    // socket; anything else is the documented `noproto` failure.
    #[test]
    fn the_second_argument_is_the_protocol() {
      clear_state();
      let result = interpret(
        "srv = SocketOpen[0]; port = srv[\"DestinationPort\"]; \
         Map[SocketConnect[{\"127.0.0.1\", port}, #][\"Protocol\"] &, \
             {\"TCP\", \"tcp\", {\"TCP\"}, \"ZMQ\", \"ZMQ_PAIR\"}]",
      )
      .unwrap();
      assert_eq!(result, "{TCP, TCP, TCP, ZMQ, ZMQ}");
    }

    #[test]
    fn a_tcp_socket_has_no_zeromq_type() {
      clear_state();
      let result = interpret(
        "srv = SocketOpen[0]; \
         {srv[\"Type\"], SocketConnect[srv[\"DestinationPort\"]][\"Type\"]}",
      )
      .unwrap();
      assert_eq!(result, "{None, None}");
    }

    #[test]
    fn an_unsupported_protocol_is_a_failure() {
      clear_state();
      assert_eq!(
        interpret("ToString[SocketConnect[\"127.0.0.1:80\", 42], InputForm]")
          .unwrap(),
        "Failure[\"SocketsLink\", <|\"MessageTemplate\" :> \
         SocketConnect::noproto, \"MessageParameters\" -> {\"42\"}|>]"
      );
      clear_state();
      // `SocketOpen["127.0.0.1", 0]` reads the `0` as a protocol, so the
      // host/port pair is a failure there too — under `SocketOpen`'s own
      // message tag.
      assert_eq!(
        interpret("ToString[SocketOpen[\"127.0.0.1\", 0], InputForm]").unwrap(),
        "Failure[\"SocketsLink\", <|\"MessageTemplate\" :> \
         SocketOpen::noproto, \"MessageParameters\" -> {\"0\"}|>]"
      );
    }
  }

  mod properties {
    use super::*;

    #[test]
    fn socket_properties_are_the_documented_set() {
      clear_state();
      let result = interpret("SocketOpen[0][\"Properties\"]").unwrap();
      assert_eq!(
        result,
        "{ConnectedClients, DestinationHostname, DestinationIPAddress, \
         DestinationPort, DirectionType, InprocQ, Protocol, Scheme, \
         SocketListener, Type, UUID}"
      );
    }

    #[test]
    fn transport_properties_describe_tcp() {
      clear_state();
      let result = interpret(
        "srv = SocketOpen[0]; \
         {srv[\"Protocol\"], srv[\"Scheme\"], srv[\"InprocQ\"], \
          srv[\"DirectionType\"]}",
      )
      .unwrap();
      assert_eq!(result, "{TCP, tcp, False, Server}");
    }

    #[test]
    fn a_connection_reports_itself_as_a_client() {
      clear_state();
      let result = interpret(
        "srv = SocketOpen[0]; \
         SocketConnect[srv[\"DestinationPort\"]][\"DirectionType\"]",
      )
      .unwrap();
      assert_eq!(result, "Client");
    }

    #[test]
    fn destination_ip_address_is_an_ip_address_object() {
      clear_state();
      let result =
        interpret("SocketOpen[0][\"DestinationIPAddress\"]").unwrap();
      assert_eq!(result, "IPAddress[127.0.0.1]");
    }

    #[test]
    fn an_unknown_property_is_the_empty_list() {
      clear_state();
      // wolframscript answers `{}` for a property it does not keep, such as
      // `"SourcePort"`, rather than complaining.
      let result = interpret("SocketOpen[0][\"SourcePort\"]").unwrap();
      assert_eq!(result, "{}");
    }

    #[test]
    fn a_socket_points_back_at_its_listener() {
      clear_state();
      let result = interpret(
        "srv = SocketOpen[0]; lis = SocketListen[srv, Identity]; \
         srv[\"SocketListener\"] === lis",
      )
      .unwrap();
      assert_eq!(result, "True");
    }

    // `"SocketListener"` is a property wolframscript *does* keep, so an
    // absent listener reads as `None` rather than as the `{}` an unknown
    // property gives.
    #[test]
    fn a_socket_without_a_listener_reports_none() {
      clear_state();
      let result = interpret("SocketOpen[0][\"SocketListener\"]").unwrap();
      assert_eq!(result, "None");
    }

    #[test]
    fn listener_properties_are_the_documented_set() {
      clear_state();
      let result = interpret(
        "srv = SocketOpen[0]; SocketListen[srv, Identity][\"Properties\"]",
      )
      .unwrap();
      assert_eq!(
        result,
        "{CharacterEncoding, HandlerFunctions, HandlerFunctionsKeys, \
         RecordSeparators, Socket}"
      );
    }

    #[test]
    fn a_listener_points_back_at_its_socket() {
      clear_state();
      let result = interpret(
        "srv = SocketOpen[0]; lis = SocketListen[srv, Identity]; \
         lis[\"Socket\"] === srv",
      )
      .unwrap();
      assert_eq!(result, "True");
    }

    // `HandlerFunctionsKeys` is the *option* — which keys the handler asked
    // for — not the keys the association actually carries. Its default names
    // four of the seven, and it can be set.
    #[test]
    fn handler_functions_keys_is_the_option_not_the_association() {
      clear_state();
      let result = interpret(
        "srv = SocketOpen[0]; \
         SocketListen[srv, Identity][\"HandlerFunctionsKeys\"]",
      )
      .unwrap();
      assert_eq!(result, "{Timestamp, Socket, SourceSocket, Data}");
    }

    #[test]
    fn handler_functions_keys_can_be_set() {
      clear_state();
      let result = interpret(
        "srv = SocketOpen[0]; \
         lis = SocketListen[srv, Identity, HandlerFunctionsKeys -> {\"Data\"}]; \
         {lis[\"HandlerFunctionsKeys\"], Keys[lis[\"HandlerFunctions\"]]}",
      )
      .unwrap();
      assert_eq!(result, "{{Data}, {DataReceived}}");
    }

    // The event an incoming chunk is filed under is `"DataReceived"` — the
    // only handler name wolframscript accepts.
    #[test]
    fn a_bare_handler_is_the_data_received_handler() {
      clear_state();
      let result = interpret(
        "srv = SocketOpen[0]; \
         Keys[SocketListen[srv, Identity][\"HandlerFunctions\"]]",
      )
      .unwrap();
      assert_eq!(result, "{DataReceived}");
    }
  }

  mod transfer {
    use super::*;

    #[test]
    fn a_handler_sees_what_a_client_writes() {
      clear_state();
      let script = format!(
        "got = \"\"; {setup} WriteString[c, \"ping\"]; {wait} got",
        setup = echo_setup("(got = #[\"Data\"]) &"),
        wait = wait_until("got =!= \"\""),
      );
      assert_eq!(interpret(&script).unwrap(), "ping");
    }

    #[test]
    fn an_echo_server_answers_a_blocking_read() {
      clear_state();
      // The answer only exists once the handler has run, and the handler
      // runs on this thread — so the blocking read has to keep the event
      // queue moving while it waits, or this deadlocks.
      let script = format!(
        "{setup} WriteString[c, \"hi\"]; \
         ByteArrayToString[SocketReadMessage[c]]",
        setup = echo_setup(
          "WriteString[#[\"SourceSocket\"], \"echo:\" <> #[\"Data\"]] &"
        ),
      );
      assert_eq!(interpret(&script).unwrap(), "echo:hi");
    }

    #[test]
    fn socket_read_message_hands_back_a_byte_array() {
      clear_state();
      let script = format!(
        "{setup} WriteString[c, \"go\"]; Head[SocketReadMessage[c]]",
        setup = echo_setup("WriteString[#[\"SourceSocket\"], \"abcd\"] &"),
      );
      assert_eq!(interpret(&script).unwrap(), "ByteArray");
    }

    #[test]
    fn a_bounded_read_takes_only_what_was_asked_for() {
      clear_state();
      // `SocketReadMessage[sock, n]` never hands over more than `n` bytes
      // and never waits: with nothing pending it stays unevaluated, which
      // is what wolframscript does. Each read's result is matched directly:
      // stored in a variable, an unevaluated read would be re-evaluated —
      // read again — every time the variable is used, losing bytes.
      let script = format!(
        "{setup} WriteString[c, \"go\"]; \
         parts = {{}}; \
         Do[Replace[SocketReadMessage[c, 2], \
              {{b_ByteArray :> AppendTo[parts, ByteArrayToString[b]], \
               _ :> Pause[0.02]}}], \
           {{60}}]; \
         {{StringJoin[parts], Max[Map[StringLength, parts]]}}",
        setup = echo_setup("WriteString[#[\"SourceSocket\"], \"abcdef\"] &"),
      );
      assert_eq!(interpret(&script).unwrap(), "{abcdef, 2}");
    }

    #[test]
    fn read_line_time_constraint_handles_an_idle_then_active_socket() {
      clear_state();
      let script = format!(
        "{setup} empty = ReadLine[c, TimeConstraint -> 0.02];
         WriteString[c, \"go\"]; {{empty, ReadLine[c, TimeConstraint -> 5]}}",
        setup = echo_setup("WriteString[#[\"SourceSocket\"], \"reply\\n\"] &"),
      );
      assert_eq!(interpret(&script).unwrap(), "{EndOfFile, reply}");
    }

    #[test]
    fn read_line_reads_a_line_at_a_time() {
      clear_state();
      let script = format!(
        "{setup} WriteString[c, \"go\"]; {{ReadLine[c], ReadLine[c]}}",
        setup = echo_setup("WriteString[#[\"SourceSocket\"], \"a\\nb\\n\"] &"),
      );
      assert_eq!(interpret(&script).unwrap(), "{a, b}");
    }

    #[test]
    fn read_string_reads_until_the_peer_closes() {
      clear_state();
      let script = format!(
        "{setup} WriteString[c, \"go\"]; ReadString[c]",
        setup = echo_setup(
          "(WriteString[#[\"SourceSocket\"], \"done\"]; \
            Close[#[\"SourceSocket\"]]) &"
        ),
      );
      assert_eq!(interpret(&script).unwrap(), "done");
    }

    #[test]
    fn binary_read_list_reads_bytes_until_close() {
      clear_state();
      let script = format!(
        "{setup} WriteString[c, \"go\"]; BinaryReadList[c]",
        setup = echo_setup(
          "(BinaryWrite[#[\"SourceSocket\"], ByteArray[{1, 2, 255}]]; \
            Close[#[\"SourceSocket\"]]) &"
        ),
      );
      assert_eq!(interpret(&script).unwrap(), "{1, 2, 255}");
    }

    #[test]
    fn read_takes_one_byte_at_a_time() {
      clear_state();
      let script = format!(
        "{setup} WriteString[c, \"go\"]; {{Read[c, Byte], Read[c, Character]}}",
        setup = echo_setup("WriteString[#[\"SourceSocket\"], \"AB\"] &"),
      );
      assert_eq!(interpret(&script).unwrap(), "{65, B}");
    }

    #[test]
    fn a_handler_gets_the_documented_keys() {
      clear_state();
      let script = format!(
        "keys = {{}}; {setup} WriteString[c, \"x\"]; {wait} keys",
        setup = echo_setup("(keys = Keys[#]) &"),
        wait = wait_until("Length[keys] > 0"),
      );
      assert_eq!(
        interpret(&script).unwrap(),
        "{TimeStamp, SourceSocket, Socket, Data, DataBytes, DataByteArray, \
         MultipartComplete}"
      );
    }

    #[test]
    fn the_three_data_keys_describe_the_same_bytes() {
      clear_state();
      let script = format!(
        "seen = {{}}; {setup} WriteString[c, \"AB\"]; {wait} seen",
        setup = echo_setup(
          "(seen = {#[\"Data\"], #[\"DataBytes\"], \
             Normal[#[\"DataByteArray\"]], #[\"MultipartComplete\"]}) &"
        ),
        wait = wait_until("Length[seen] > 0"),
      );
      assert_eq!(
        interpret(&script).unwrap(),
        "{AB, {65, 66}, {65, 66}, True}"
      );
    }

    #[test]
    fn the_handler_is_told_which_connection_spoke() {
      clear_state();
      let script = format!(
        "seen = Null; {setup} WriteString[c, \"x\"]; {wait} \
         {{seen[[1]] === srv, MemberQ[srv[\"ConnectedClients\"], seen[[2]]]}}",
        setup = echo_setup("(seen = {#[\"Socket\"], #[\"SourceSocket\"]}) &"),
        wait = wait_until("seen =!= Null"),
      );
      assert_eq!(interpret(&script).unwrap(), "{True, True}");
    }

    #[test]
    fn a_large_payload_survives_being_chunked() {
      clear_state();
      // Sixteen mebibytes arrive as a few hundred reads, so this fails at
      // once if the read loop assumed a message fits in one chunk.
      let script = format!(
        "total = 0; {setup} \
         chunk = StringRepeat[\"x\", 1048576]; \
         Do[WriteString[c, chunk], {{16}}]; \
         {wait} total",
        setup = echo_setup("(total = total + Length[#[\"DataByteArray\"]]) &"),
        wait = wait_until("total >= 16777216"),
      );
      assert_eq!(interpret(&script).unwrap(), "16777216");
    }
  }

  mod waiting {
    use super::*;

    #[test]
    fn socket_ready_q_is_false_before_anything_arrives() {
      clear_state();
      let script =
        format!("{setup} SocketReadyQ[c]", setup = echo_setup("Identity"));
      assert_eq!(interpret(&script).unwrap(), "False");
    }

    #[test]
    fn socket_ready_q_waits_out_its_timeout() {
      clear_state();
      let script = format!(
        "{setup} WriteString[c, \"go\"]; SocketReadyQ[c, 5]",
        setup = echo_setup("WriteString[#[\"SourceSocket\"], \"back\"] &"),
      );
      assert_eq!(interpret(&script).unwrap(), "True");
    }

    #[test]
    fn socket_wait_next_names_the_socket_that_spoke() {
      clear_state();
      let script = format!(
        "{setup} WriteString[c, \"go\"]; SocketWaitNext[{{c}}, 5] === c",
        setup = echo_setup("WriteString[#[\"SourceSocket\"], \"back\"] &"),
      );
      assert_eq!(interpret(&script).unwrap(), "True");
    }

    #[test]
    fn socket_wait_next_stays_unevaluated_when_nothing_arrives() {
      clear_state();
      // wolframscript leaves the call unevaluated rather than returning a
      // failure when the timeout runs out.
      let script = format!(
        "{setup} Head[SocketWaitNext[{{c}}, 1]]",
        setup = echo_setup("Identity"),
      );
      assert_eq!(interpret(&script).unwrap(), "SocketWaitNext");
    }

    #[test]
    fn socket_wait_all_returns_the_sockets_it_was_given() {
      clear_state();
      let script = format!(
        "{setup} WriteString[c, \"go\"]; SocketWaitAll[{{c}}, 5] === {{c}}",
        setup = echo_setup("WriteString[#[\"SourceSocket\"], \"back\"] &"),
      );
      assert_eq!(interpret(&script).unwrap(), "True");
    }

    fn port(socket: &str) -> u16 {
      interpret(&format!(r#"{socket}["DestinationPort"]"#))
        .unwrap()
        .parse()
        .unwrap()
    }

    #[test]
    fn listener_wait_uses_event_order_and_runs_unrelated_callbacks_once() {
      clear_state();
      interpret(concat!(
        "a = SocketOpen[0]; b = SocketOpen[0]; other = SocketOpen[0]; ",
        "order = {}; ",
        r#"SocketListen[a, HandlerFunctions -> <|"Accepted" -> (AppendTo[order, 1] &)|>]; "#,
        r#"SocketListen[b, HandlerFunctions -> <|"Accepted" -> (AppendTo[order, 2] &)|>]; "#,
        r#"SocketListen[other, HandlerFunctions -> <|"Accepted" -> (AppendTo[order, 3] &)|>];"#,
      )).unwrap();
      let (a, b, other) = (port("a"), port("b"), port("other"));
      let peer = std::thread::spawn(move || {
        let mut connections = Vec::new();
        for port in [other, b, a] {
          std::thread::sleep(std::time::Duration::from_millis(60));
          connections
            .push(std::net::TcpStream::connect(("127.0.0.1", port)).unwrap());
        }
        connections
      });
      let result = interpret(
        "first = SocketWaitNext[{a, b}, 3]; following = SocketWaitNext[a, 3];          {first === b, following === a, order}",
      );
      drop(peer.join().unwrap());
      clear_state();
      assert_eq!(result.unwrap(), "{True, True, {3, 2, 1}}");
    }

    #[test]
    fn scheduled_tasks_run_during_wait_without_signaling_socket_readiness() {
      clear_state();
      let result = interpret(concat!(
        "srv = SocketOpen[0]; SocketListen[srv, Identity]; seen = {}; ",
        "gone = SessionSubmit[ScheduledTask[AppendTo[seen, cancelled], {.1}]]; ",
        "SessionSubmit[ScheduledTask[(AppendTo[seen, first]; TaskRemove[gone]; ",
        "SessionSubmit[ScheduledTask[AppendTo[seen, followup], {.02}]]), {.03}]]; ",
        "waited = Head[SocketWaitNext[srv, .2]]; {waited, seen, Length[Tasks[]]}",
      ));
      clear_state();
      assert_eq!(result.unwrap(), "{SocketWaitNext, {first, followup}, 0}");
    }

    #[test]
    fn repeating_task_can_remove_itself_during_a_listener_wait() {
      clear_state();
      let start = std::time::Instant::now();
      let result = interpret(concat!(
        "a = SocketOpen[0]; SocketListen[a, Identity]; n = 0; ",
        "t = SessionSubmit[ScheduledTask[(n++; If[n === 3, TaskRemove[t]]), .02]]; ",
        "waited = Head[SocketWaitNext[a, .18]]; {waited, n, Length[Tasks[]]}",
      ));
      let elapsed = start.elapsed();
      clear_state();
      assert_eq!(result.unwrap(), "{SocketWaitNext, 3, 0}");
      assert!(
        elapsed >= std::time::Duration::from_millis(170),
        "{elapsed:?}"
      );
    }

    #[test]
    fn scheduled_callback_can_make_both_sockets_ready_during_wait_all() {
      clear_state();
      interpret(concat!(
        "a = SocketOpen[0]; b = SocketOpen[0]; SocketListen[a, Identity]; SocketListen[b, Identity]; ",
        r#"pa = a["DestinationPort"]; pb = b["DestinationPort"]; "#,
      )).unwrap();
      let (a, b) = (port("a"), port("b"));
      let (done, watchdog) = std::sync::mpsc::channel();
      let peer = std::thread::spawn(move || {
        if watchdog
          .recv_timeout(std::time::Duration::from_millis(700))
          .is_ok()
        {
          return;
        }
        // Even a broken timer and TimeConstrained path can finish after
        // these independent connections deliver both readiness events.
        let _a = std::net::TcpStream::connect(("127.0.0.1", a)).unwrap();
        let _b = std::net::TcpStream::connect(("127.0.0.1", b)).unwrap();
      });
      let result = interpret(concat!(
        "fired = False; ",
        "SessionSubmit[ScheduledTask[(ca = SocketConnect[pa]; Pause[.04]; ",
        "cb = SocketConnect[pb]; Pause[.04]; fired = True), {.03}]]; ",
        "waited = TimeConstrained[SocketWaitAll[{b, a}], 2, timed]; {waited === {b, a}, fired}",
      ));
      let watchdog_disarmed = done.send(()).is_ok();
      peer.join().unwrap();
      clear_state();
      assert!(watchdog_disarmed, "scheduled readiness arrived too late");
      assert_eq!(result.unwrap(), "{True, True}");
    }

    #[test]
    fn scheduled_callback_errors_escape_the_wait() {
      clear_state();
      let result = interpret(concat!(
        "a = SocketOpen[0]; SocketListen[a, Identity]; ",
        "SessionSubmit[ScheduledTask[Throw[42, token], {.03}]]; ",
        "Catch[SocketWaitNext[a, .5], token]",
      ));
      clear_state();
      assert_eq!(result.unwrap(), "42");
    }

    #[test]
    fn time_constraint_interrupts_socket_wait_without_a_socket_timeout() {
      clear_state();
      interpret("a = SocketOpen[0]; SocketListen[a, Identity];").unwrap();
      let a = port("a");
      // Safety net to unblock a regression in the indefinite receive path.
      let peer = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(800));
        std::net::TcpStream::connect(("127.0.0.1", a)).unwrap()
      });
      let start = std::time::Instant::now();
      let result = interpret("TimeConstrained[SocketWaitNext[a], .05, timed]");
      let elapsed = start.elapsed();
      drop(peer.join().unwrap());
      clear_state();
      assert_eq!(result.unwrap(), "timed");
      assert!(
        elapsed < std::time::Duration::from_millis(500),
        "{elapsed:?}"
      );
    }

    #[test]
    fn socket_wait_yields_to_due_tasks_under_unrelated_listener_traffic() {
      clear_state();
      // A direct peer that stays silent keeps each data callback busy
      // without using Pause, which would itself pump scheduled tasks.
      let silent = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
      let silent_port = silent.local_addr().unwrap().port();
      interpret(&format!("silent = SocketConnect[{silent_port}];")).unwrap();
      interpret(concat!(
        "a = SocketOpen[0]; other = SocketOpen[0]; count = 0; ",
        "SocketListen[a, Identity]; ",
        r#"SocketListen[other, HandlerFunctions -> <|"DataReceived" -> ((count += Boole[!SocketReadyQ[silent, .008]]) &)|>]; "#,
        r#"pa = a["DestinationPort"];"#,
      )).unwrap();
      let other = port("other");
      let peer = std::thread::spawn(move || {
        use std::io::Write;
        let mut stream =
          std::net::TcpStream::connect(("127.0.0.1", other)).unwrap();
        for _ in 0..200 {
          if stream.write_all(b"x").is_err() {
            break;
          }
          std::thread::sleep(std::time::Duration::from_millis(2));
        }
      });
      let result = interpret(concat!(
        "SessionSubmit[ScheduledTask[(at = count; ca = SocketConnect[pa]), {.08}]]; ",
        "waited = SocketWaitNext[a, 1]; {waited === a, IntegerQ[at], at < 25}",
      ));
      peer.join().unwrap();
      clear_state();
      assert_eq!(result.unwrap(), "{True, True, True}");
    }

    #[test]
    fn listener_wait_all_preserves_input_order_across_staggered_arrivals() {
      clear_state();
      interpret("a = SocketOpen[0]; b = SocketOpen[0]; SocketListen[a, Identity]; SocketListen[b, Identity];").unwrap();
      let (a, b) = (port("a"), port("b"));
      let peer = std::thread::spawn(move || {
        let mut connections = Vec::new();
        for port in [b, a] {
          std::thread::sleep(std::time::Duration::from_millis(60));
          connections
            .push(std::net::TcpStream::connect(("127.0.0.1", port)).unwrap());
        }
        connections
      });
      let result = interpret("SocketWaitAll[{a, b}, 3] === {a, b}");
      drop(peer.join().unwrap());
      clear_state();
      assert_eq!(result.unwrap(), "True");
    }

    #[test]
    fn listener_wait_does_not_restart_its_timeout_after_unrelated_events() {
      clear_state();
      interpret(concat!(
        "a = SocketOpen[0]; other = SocketOpen[0]; count = 0; ",
        "SocketListen[a, Identity]; ",
        r#"SocketListen[other, HandlerFunctions -> <|"Accepted" -> (count += 1 &)|>];"#,
      )).unwrap();
      let other = port("other");
      let peer = std::thread::spawn(move || {
        let mut connections = Vec::new();
        for _ in 0..20 {
          std::thread::sleep(std::time::Duration::from_millis(40));
          connections
            .push(std::net::TcpStream::connect(("127.0.0.1", other)).unwrap());
        }
        connections
      });
      let start = std::time::Instant::now();
      let result =
        interpret("{Head[SocketWaitNext[a, 0.3]], count > 0, count < 20}");
      let elapsed = start.elapsed();
      drop(peer.join().unwrap());
      clear_state();
      assert_eq!(result.unwrap(), "{SocketWaitNext, True, True}");
      assert!(
        elapsed < std::time::Duration::from_millis(750),
        "{elapsed:?}"
      );
    }

    #[test]
    fn nested_listener_wait_leaves_queued_callbacks_for_outer_dispatch() {
      clear_state();
      interpret(concat!(
        "a = SocketOpen[0]; count = 0; nested = Null; ",
        r#"SocketListen[a, HandlerFunctions -> <|"Accepted" -> "#,
        "((count += 1; If[count === 1, nested = Head[SocketWaitNext[a, 0.2]]]) &)",
        "|>];",
      )).unwrap();
      let a = port("a");
      let peer = std::thread::spawn(move || {
        let mut connections = Vec::new();
        for _ in 0..2 {
          std::thread::sleep(std::time::Duration::from_millis(60));
          connections
            .push(std::net::TcpStream::connect(("127.0.0.1", a)).unwrap());
        }
        connections
      });
      let result = interpret(
        "first = SocketWaitNext[a, 3]; Pause[0.05]; {first === a, nested, count}",
      );
      drop(peer.join().unwrap());
      clear_state();
      assert_eq!(result.unwrap(), "{True, SocketWaitNext, 2}");
    }

    #[test]
    fn mixed_wait_still_reports_direct_stream_readiness_and_eof() {
      clear_state();
      let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
      let port = listener.local_addr().unwrap().port();
      let peer = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(120));
        drop(stream);
      });
      let result = interpret(&format!(
        "a = SocketOpen[0]; SocketListen[a, Identity];          c = SocketConnect[{port}]; SocketWaitNext[{{a, c}}, 3] === c",
      ));
      peer.join().unwrap();
      clear_state();
      assert_eq!(result.unwrap(), "True");
    }

    #[test]
    fn listener_zero_timeout_reports_no_activity_without_blocking() {
      clear_state();
      let result = interpret(
        "a = SocketOpen[0]; SocketListen[a, Identity];          {Head[SocketWaitNext[a, 0]], Head[SocketWaitAll[{a}, 0]]}",
      );
      clear_state();
      assert_eq!(result.unwrap(), "{SocketWaitNext, SocketWaitAll}");
    }

    #[test]
    fn socket_wait_all_stays_unevaluated_when_nothing_arrives() {
      clear_state();
      let script = format!(
        "{setup} Head[SocketWaitAll[{{c}}, 1]]",
        setup = echo_setup("Identity"),
      );
      assert_eq!(interpret(&script).unwrap(), "SocketWaitAll");
    }
  }

  mod lifetime {
    use super::*;

    #[test]
    fn replacing_listener_routes_each_connection_to_the_new_handler_once() {
      clear_state();
      let script = format!(
        r#"srv = SocketOpen[0]; port = srv["DestinationPort"];
           old = 0; accepted = 0; received = 0;
           Do[
             SocketListen[srv, HandlerFunctions -> <|
               "Accepted" -> ((old += 1) &)
             |>];
             Pause[0.02], {{8}}
           ];
           lis = SocketListen[srv, HandlerFunctions -> <|
             "Accepted" -> ((accepted += 1) &),
             "DataReceived" -> ((received += Length[#["DataByteArray"]]) &)
           |>];
           Pause[0.1];
           clients = Table[SocketConnect[port], {{16}}];
           Scan[(WriteString[#, "x"]) &, clients];
           {wait} Pause[0.05];
           result = {{old, accepted, received, srv["SocketListener"] === lis}};
           Scan[Close, clients]; Close[srv]; result"#,
        wait = wait_until("accepted >= 16 && received >= 16"),
      );
      let script = script.replace('\n', " ");
      assert_eq!(interpret(&script).unwrap(), "{0, 16, 16, True}");
    }

    #[test]
    fn accepted_callback_can_delete_its_listener_during_a_burst() {
      clear_state();
      let script = format!(
        r#"srv = SocketOpen[0]; port = srv["DestinationPort"];
           accepted = 0;
           lis = SocketListen[srv, HandlerFunctions -> <|
             "Accepted" -> ((accepted += 1; DeleteObject[lis]) &)
           |>];
           clients = Table[SocketConnect[port], {{16}}];
           {wait} Pause[0.1];
           result = {{accepted, srv["SocketListener"] === None}};
           Scan[Close, clients]; Close[srv]; result"#,
        wait = wait_until("accepted > 0"),
      );
      let script = script.replace('\n', " ");
      assert_eq!(interpret(&script).unwrap(), "{1, True}");
    }

    #[test]
    fn clearing_idle_listeners_releases_bound_ports() {
      clear_state();
      for _ in 0..4 {
        let port = interpret(
          r#"srv = SocketOpen[{"127.0.0.1", 0}];
             SocketListen[srv, Identity]; srv["DestinationPort"]"#,
        )
        .unwrap()
        .parse::<u16>()
        .unwrap();
        clear_state();
        std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
      }
    }

    #[test]
    fn sockets_lists_what_is_open() {
      clear_state();
      let result =
        interpret("srv = SocketOpen[0]; Sockets[] === {srv}").unwrap();
      assert_eq!(result, "True");
    }

    #[test]
    fn closing_takes_a_socket_off_the_list() {
      clear_state();
      let result =
        interpret("srv = SocketOpen[0]; Close[srv]; Sockets[]").unwrap();
      assert_eq!(result, "{}");
    }

    // `Close` answers with the endpoint it closed, spelled `"host:port"`,
    // not with the socket object. `DeleteObject` on a socket is the same
    // operation and answers the same way. The port is read *before* the
    // close: a closed socket's properties are a `Failure` in wolframscript.
    #[test]
    fn close_hands_back_the_endpoint_it_closed() {
      clear_state();
      let result = interpret(
        "srv = SocketOpen[0]; port = srv[\"DestinationPort\"]; \
         Close[srv] === \"127.0.0.1:\" <> ToString[port]",
      )
      .unwrap();
      assert_eq!(result, "True");
      clear_state();
      let result = interpret(
        "srv = SocketOpen[0]; port = srv[\"DestinationPort\"]; \
         DeleteObject[srv] === \"127.0.0.1:\" <> ToString[port]",
      )
      .unwrap();
      assert_eq!(result, "True");
    }

    #[test]
    fn reading_a_closed_socket_says_so() {
      clear_state();
      let script = format!(
        "{setup} Close[c]; SocketReadMessage[c]",
        setup = echo_setup("Identity"),
      );
      let result = interpret_with_stdout(&script).unwrap();
      assert_eq!(result.result, "$Failed");
      assert!(
        result
          .warnings
          .iter()
          .any(|w| w.contains("is invalid or not open.")),
        "expected the invalid-socket line, got {:?}",
        result.warnings
      );
    }

    #[test]
    fn a_closed_socket_answers_no_property() {
      clear_state();
      // wolframscript rejects every query on a closed socket — the port as
      // much as the UUID or the property list — so the object cannot be used
      // to read back what it was connected to. The port has to be taken
      // while the socket is still open.
      let result = interpret(
        "srv = SocketOpen[0]; p = srv[\"DestinationPort\"]; Close[srv]; \
         {IntegerQ[p], srv[\"DestinationPort\"], srv[\"UUID\"], \
          srv[\"Properties\"]}",
      )
      .unwrap();
      assert_eq!(result, "{True, $Failed, $Failed, $Failed}");
    }

    #[test]
    fn a_rejected_property_query_prints_nothing() {
      clear_state();
      // Unlike a read, wolframscript prints no line here: the failure is the
      // value it returns. Printing one would land in the middle of whatever
      // expression asked for the property.
      let result = interpret_with_stdout(
        "srv = SocketOpen[0]; Close[srv]; srv[\"DestinationPort\"]",
      )
      .unwrap();
      assert_eq!(result.result, "$Failed");
      assert!(
        result.warnings.is_empty(),
        "expected no message, got {:?}",
        result.warnings
      );
    }

    #[test]
    fn the_invalid_socket_line_is_not_a_tagged_message() {
      clear_state();
      // wolframscript prints free text here and leaves `$MessageList` alone.
      let script = format!(
        "{setup} Close[c]; SocketReadMessage[c]; $MessageList",
        setup = echo_setup("Identity"),
      );
      assert_eq!(interpret(&script).unwrap(), "{}");
    }

    #[test]
    fn connecting_to_a_dead_port_fails_only_on_use() {
      clear_state();
      // `SocketConnect` says nothing about a refused connection; the
      // complaint comes when the socket is first used.
      let opened = interpret("Head[SocketConnect[\"127.0.0.1:1\"]]").unwrap();
      assert_eq!(opened, "SocketObject");
      clear_state();
      let result = interpret_with_stdout(
        "c = SocketConnect[\"127.0.0.1:1\"]; SocketReadMessage[c]",
      )
      .unwrap();
      assert_eq!(result.result, "$Failed");
      assert!(
        result
          .warnings
          .iter()
          .any(|w| w.contains("is invalid or not open.")),
        "expected the invalid-socket line, got {:?}",
        result.warnings
      );
    }

    #[test]
    fn deleting_a_listener_returns_null() {
      clear_state();
      let result = interpret(
        "srv = SocketOpen[0]; \
         DeleteObject[SocketListen[srv, Identity]] === Null",
      )
      .unwrap();
      assert_eq!(result, "True");
    }

    #[test]
    fn a_deleted_listener_is_off_its_socket() {
      clear_state();
      let result = interpret(
        "srv = SocketOpen[0]; lis = SocketListen[srv, Identity]; \
         DeleteObject[lis]; srv[\"SocketListener\"]",
      )
      .unwrap();
      assert_eq!(result, "None");
    }

    #[test]
    fn closing_a_server_closes_the_connections_it_accepted() {
      clear_state();
      // Only the client end is left: the listening socket and the
      // connection it accepted both went with the close.
      let script = format!(
        "seen = Null; {setup} WriteString[c, \"x\"]; {wait} \
         Close[srv]; Sockets[] === {{c}}",
        setup = echo_setup("(seen = #[\"SourceSocket\"]) &"),
        wait = wait_until("seen =!= Null"),
      );
      assert_eq!(interpret(&script).unwrap(), "True");
    }

    #[test]
    fn closing_one_connection_leaves_the_listener_running() {
      clear_state();
      // An echo handler that closes the client it just answered must not
      // take the server down with it.
      let script = format!(
        "{setup} WriteString[c, \"one\"]; \
         first = ReadString[c]; \
         c2 = SocketConnect[port]; WriteString[c2, \"two\"]; \
         {{first, ReadString[c2]}}",
        setup = echo_setup(
          "(WriteString[#[\"SourceSocket\"], \"got:\" <> #[\"Data\"]]; \
            Close[#[\"SourceSocket\"]]) &"
        ),
      );
      assert_eq!(interpret(&script).unwrap(), "{got:one, got:two}");
    }
  }

  mod listener_options {
    use super::*;

    #[test]
    fn a_listener_reports_its_socket_listen_options() {
      clear_state();
      let result = interpret(
        "srv = SocketOpen[0]; l = SocketListen[srv, f]; \
         {l[{\"CharacterEncoding\", \"RecordSeparators\"}], Keys[Options[l]], \
          l[{\"CharacterEncoding\"}], l[\"DestinationPort\"] === \
          srv[\"DestinationPort\"]}",
      )
      .unwrap();
      assert_eq!(
        result,
        "{{CharacterEncoding -> UTF8, RecordSeparators -> None}, \
         {CharacterEncoding, HandlerFunctions, HandlerFunctionsKeys, \
         RecordSeparators}, UTF8, True}"
      );
    }

    #[test]
    fn a_handler_gets_a_date_and_utf8_data() {
      clear_state();
      let script = format!(
        "got = {{}}; {setup} WriteString[c, \"x\"]; {wait} \
         {{Head[got[[1]][\"TimeStamp\"]], \
           ToString[Extract[got[[1]], Key[\"Data\"], Hold], InputForm]}}",
        setup = echo_setup("AppendTo[got, #] &"),
        wait = wait_until("got =!= {}"),
      );
      assert_eq!(
        interpret(&script).unwrap(),
        "{DateObject, Hold[ByteArrayToString[ByteArray[\"eA==\"], \"UTF8\"]]}"
      );
    }

    #[test]
    fn connected_clients_by_socket_role() {
      clear_state();
      let script = format!(
        "seen = Null; {setup} WriteString[c, \"x\"]; {wait} \
         {{c[\"ConnectedClients\"], seen[\"ConnectedClients\"] === {{seen}}, \
           srv[\"ConnectedClients\"] === {{seen}}}}",
        setup = echo_setup("(seen = #[\"SourceSocket\"]) &"),
        wait = wait_until("seen =!= Null"),
      );
      assert_eq!(interpret(&script).unwrap(), "{None, True, True}");
    }
  }
}
