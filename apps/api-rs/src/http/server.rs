//! A blocking, thread-pooled HTTP/1.1 server over `std::net`.

use std::io::{BufReader, BufWriter};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

use crate::http::router::Router;
use crate::http::Request;
use crate::AppState;

/// A fixed-size pool of worker threads consuming connections from a channel.
struct ThreadPool {
    sender: Option<Sender<TcpStream>>,
    workers: Vec<thread::JoinHandle<()>>,
}

impl ThreadPool {
    fn new(size: usize, router: Arc<Router>, state: Arc<AppState>) -> ThreadPool {
        let (sender, receiver) = mpsc::channel::<TcpStream>();
        let receiver = Arc::new(Mutex::new(receiver));
        let mut workers = Vec::with_capacity(size);
        for _ in 0..size {
            workers.push(spawn_worker(
                Arc::clone(&receiver),
                Arc::clone(&router),
                Arc::clone(&state),
            ));
        }
        ThreadPool {
            sender: Some(sender),
            workers,
        }
    }

    fn submit(&self, stream: TcpStream) {
        if let Some(sender) = &self.sender {
            let _ = sender.send(stream);
        }
    }
}

impl Drop for ThreadPool {
    fn drop(&mut self) {
        // Closing the sender lets workers observe a disconnected channel and exit.
        drop(self.sender.take());
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

fn spawn_worker(
    receiver: Arc<Mutex<Receiver<TcpStream>>>,
    router: Arc<Router>,
    state: Arc<AppState>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || loop {
        let stream = {
            let guard = match receiver.lock() {
                Ok(guard) => guard,
                Err(_) => return,
            };
            match guard.recv() {
                Ok(stream) => stream,
                Err(_) => return, // channel closed: shut down.
            }
        };
        handle_connection(stream, &router, &state);
    })
}

/// Serve keep-alive requests on a single connection until the peer closes it
/// or a parse error occurs.
fn handle_connection(stream: TcpStream, router: &Router, state: &Arc<AppState>) {
    let read_stream = match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    };
    let mut reader = BufReader::new(read_stream);
    let mut writer = BufWriter::new(stream);

    loop {
        match Request::parse(&mut reader) {
            Ok(Some(request)) => {
                // Honor the client's keep-alive preference (HTTP/1.1 defaults to
                // keep-alive; `Connection: close` closes after one response).
                let keep_alive = !request
                    .header("connection")
                    .map(|c| c.eq_ignore_ascii_case("close"))
                    .unwrap_or(false);

                let response = router.dispatch(request, state).with_header(
                    "Connection",
                    if keep_alive { "keep-alive" } else { "close" },
                );
                if response.write_to(&mut writer).is_err() {
                    return;
                }
                if !keep_alive {
                    return;
                }
            }
            Ok(None) => return, // clean EOF
            Err(_) => return,   // malformed request; drop the connection
        }
    }
}

/// A running server bound to a concrete local address.
pub struct Server {
    listener: TcpListener,
    router: Arc<Router>,
    state: Arc<AppState>,
    workers: usize,
}

impl Server {
    /// Bind to the given address. Use a port of `0` to let the OS choose one.
    pub fn bind<A: ToSocketAddrs>(
        addr: A,
        router: Router,
        state: Arc<AppState>,
    ) -> std::io::Result<Server> {
        let listener = TcpListener::bind(addr)?;
        Ok(Server {
            listener,
            router: Arc::new(router),
            state,
            workers: 8,
        })
    }

    /// Configure the worker-thread count (defaults to 8).
    pub fn workers(mut self, n: usize) -> Server {
        self.workers = n.max(1);
        self
    }

    /// The address the server is actually bound to.
    pub fn local_addr(&self) -> std::io::Result<std::net::SocketAddr> {
        self.listener.local_addr()
    }

    /// Accept connections forever, dispatching each onto the thread pool.
    pub fn run(self) -> std::io::Result<()> {
        let pool = ThreadPool::new(self.workers, self.router, self.state);
        for stream in self.listener.incoming() {
            match stream {
                Ok(stream) => pool.submit(stream),
                Err(_) => continue,
            }
        }
        Ok(())
    }
}
