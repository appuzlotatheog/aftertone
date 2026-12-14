import ctypes as c, os, sys, time
X=c.CDLL("libX11.so.6"); T=c.CDLL("libXtst.so.6")
p=c.c_void_p
X.XOpenDisplay.argtypes=[c.c_char_p]; X.XOpenDisplay.restype=p
d=X.XOpenDisplay(os.environ["DISPLAY"].encode())
assert d, "test display unavailable"
X.XDefaultRootWindow.argtypes=[p]; X.XDefaultRootWindow.restype=c.c_ulong
root=X.XDefaultRootWindow(d)
T.XTestFakeMotionEvent.argtypes=[p,c.c_int,c.c_int,c.c_int,c.c_ulong]
T.XTestFakeButtonEvent.argtypes=[p,c.c_uint,c.c_int,c.c_ulong]
T.XTestFakeKeyEvent.argtypes=[p,c.c_uint,c.c_int,c.c_ulong]
X.XStringToKeysym.argtypes=[c.c_char_p]; X.XStringToKeysym.restype=c.c_ulong
X.XKeysymToKeycode.argtypes=[p,c.c_ulong]; X.XKeysymToKeycode.restype=c.c_uint
X.XFlush.argtypes=[p]
X.XSync.argtypes=[p,c.c_int]
X.XQueryTree.argtypes=[p,c.c_ulong,c.POINTER(c.c_ulong),c.POINTER(c.c_ulong),c.POINTER(c.POINTER(c.c_ulong)),c.POINTER(c.c_uint)]
X.XFetchName.argtypes=[p,c.c_ulong,c.POINTER(c.c_char_p)]
X.XResizeWindow.argtypes=[p,c.c_ulong,c.c_uint,c.c_uint]
X.XSetInputFocus.argtypes=[p,c.c_ulong,c.c_int,c.c_ulong]
X.XInternAtom.argtypes=[p,c.c_char_p,c.c_int]
X.XInternAtom.restype=c.c_ulong
class ClientData(c.Union):
    _fields_=[("values", c.c_long*5)]
class ClientMessage(c.Structure):
    _fields_=[("type",c.c_int),("serial",c.c_ulong),("send_event",c.c_int),("display",p),
              ("window",c.c_ulong),("message_type",c.c_ulong),("format",c.c_int),("data",ClientData)]
X.XSendEvent.argtypes=[p,c.c_ulong,c.c_int,c.c_long,c.POINTER(ClientMessage)]
kids=c.POINTER(c.c_ulong)(); a=c.c_ulong(); b=c.c_ulong(); n=c.c_uint()
X.XQueryTree(d,root,c.byref(a),c.byref(b),c.byref(kids),c.byref(n))
win=None
for i in range(n.value):
    name=c.c_char_p()
    if X.XFetchName(d,kids[i],c.byref(name)) and name.value==b"Aftertone":
        win=kids[i]
assert win,"Aftertone window missing"
X.XSetInputFocus(d,win,1,0)
def key(name):
    code=X.XKeysymToKeycode(d,X.XStringToKeysym(name.encode()))
    assert code,name
    T.XTestFakeKeyEvent(d,code,1,0);T.XTestFakeKeyEvent(d,code,0,0)
for command in sys.argv[1:]:
    args=command.split(",")
    if args[0]=="c":
        T.XTestFakeMotionEvent(d,0,int(args[1]),int(args[2]),0)
        T.XTestFakeButtonEvent(d,1,1,0);T.XTestFakeButtonEvent(d,1,0,0)
    elif args[0]=="s":
        T.XTestFakeMotionEvent(d,0,int(args[1]),int(args[2]),0)
        for _ in range(int(args[3])):T.XTestFakeButtonEvent(d,5,1,0);T.XTestFakeButtonEvent(d,5,0,0)
    elif args[0]=="r": X.XResizeWindow(d,win,int(args[1]),int(args[2]))
    elif args[0]=="k": key(args[1])
    elif args[0]=="t":
        for char in args[1]: key("space" if char==" " else char)
    elif args[0]=="w": time.sleep(float(args[1]))
    elif args[0]=="q":
        message=ClientMessage(33,0,1,d,win,X.XInternAtom(d,b"WM_PROTOCOLS",0),32)
        message.data.values[0]=X.XInternAtom(d,b"WM_DELETE_WINDOW",0)
        assert X.XSendEvent(d,win,0,0,c.byref(message))
    X.XSync(d,0)
    time.sleep(.13)
