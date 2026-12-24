#include <libproc.h>
#include <arpa/inet.h>
#include <stdlib.h>
#include <unistd.h>

// Use the SDK's Darwin layouts instead of duplicating versioned unions in Rust.
typedef void (*visitor)(void *, uint16_t, int, uint64_t, const char *);
static void enumerate(const uint16_t *ports, int size, int *pids, char *paths, uint64_t *born, int path_stride, visitor visit, void *ctx) {
    if (path_stride<1) return;
    int cap = proc_listallpids(NULL, 0) + 128;
    int *ids = calloc(cap, sizeof(int));
    if (!ids) return;
    int n = proc_listallpids(ids, cap*sizeof(int));
    for (int i=0; i<n && i<cap; i++) {
        int pid = ids[i];
        if (pid <= 0) continue;
        int bytes = proc_pidinfo(pid, PROC_PIDLISTFDS, 0, NULL, 0);
        if (bytes <= 0) continue;
        struct proc_fdinfo *fds = malloc(bytes);
        if (!fds) break;
        int count = proc_pidinfo(pid, PROC_PIDLISTFDS, 0, fds, bytes);
        for (int j=0; j<count/(int)sizeof(*fds); j++) {
            if (fds[j].proc_fdtype != PROX_FDTYPE_SOCKET) continue;
            struct socket_fdinfo s;
            if (proc_pidfdinfo(pid,fds[j].proc_fd,PROC_PIDFDSOCKETINFO,&s,sizeof(s)) != sizeof(s)) continue;
            struct tcp_sockinfo *tcp = &s.psi.soi_proto.pri_tcp;
            if (s.psi.soi_kind != SOCKINFO_TCP || tcp->tcpsi_state != TSI_S_LISTEN) continue;
            uint16_t port=ntohs(tcp->tcpsi_ini.insi_lport);
            int k=0;
            while (k<size && ports[k]!=port) k++;
            if (!visit && k==size) continue;
            struct proc_bsdinfo b;
            if (proc_pidinfo(pid,PROC_PIDTBSDINFO,0,&b,sizeof(b)) != sizeof(b)) continue;
            uint64_t started = b.pbi_start_tvsec*1000000ULL+b.pbi_start_tvusec;
            if (visit) {
                if (b.pbi_uid != getuid()) continue;
                char path[PROC_PIDPATHINFO_MAXSIZE]={0};
                proc_pidpath(pid,path,sizeof(path));
                path[sizeof(path)-1]=0;
                visit(ctx,port,pid,started,path);
                continue;
            }
            if (pids[k] && born[k] <= started) continue;
            born[k]=started;
            char *path=paths+(size_t)k*path_stride;
            path[0]=0;
            proc_pidpath(pid,path,path_stride < PROC_PIDPATHINFO_MAXSIZE ? path_stride : PROC_PIDPATHINFO_MAXSIZE);
            path[path_stride-1]=0;
            pids[k]=pid;
        }
        free(fds);
    }
    free(ids);

}

void listeners(const uint16_t *ports, int size, int *pids, char *paths, uint64_t *born, int path_stride) {
    enumerate(ports,size,pids,paths,born,path_stride,NULL,NULL);
}
void scan_all_listeners(visitor visit, void *ctx) {
    enumerate(NULL,0,NULL,NULL,NULL,1,visit,ctx);
}
